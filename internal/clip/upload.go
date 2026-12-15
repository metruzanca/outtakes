package clip

import (
	"bytes"
	"context"
	"crypto/hmac"
	"crypto/sha256"
	"encoding/hex"
	"errors"
	"fmt"
	"io"
	"net/http"
	"net/url"
	"os"
	"path"
	"strings"
	"time"
)

// S3Uploader uploads share copies to an S3-compatible endpoint using path-style
// URLs and static SigV4 credentials.
type S3Uploader struct {
	Endpoint      string
	Region        string
	Bucket        string
	Prefix        string
	PublicBaseURL string
	AccessKey     string
	SecretKey     string
	Client        *http.Client
	Now           func() time.Time
}

func NewS3Uploader(cfg S3Config, secrets Secrets) (*S3Uploader, error) {
	u := &S3Uploader{
		Endpoint:      cfg.Endpoint,
		Region:        cfg.Region,
		Bucket:        cfg.Bucket,
		Prefix:        strings.Trim(cfg.Prefix, "/"),
		PublicBaseURL: strings.TrimRight(cfg.PublicBaseURL, "/"),
		AccessKey:     secrets.S3AccessKey,
		SecretKey:     secrets.S3SecretKey,
		Client:        &http.Client{Timeout: 10 * time.Minute},
		Now:           time.Now,
	}
	if u.Region == "" {
		u.Region = "us-east-1"
	}
	if err := u.Validate(); err != nil {
		return nil, err
	}
	return u, nil
}

func (u *S3Uploader) Validate() error {
	var missing []string
	if strings.TrimSpace(u.Endpoint) == "" {
		missing = append(missing, "endpoint")
	}
	if strings.TrimSpace(u.Bucket) == "" {
		missing = append(missing, "bucket")
	}
	if strings.TrimSpace(u.AccessKey) == "" {
		missing = append(missing, "access key")
	}
	if strings.TrimSpace(u.SecretKey) == "" {
		missing = append(missing, "secret key")
	}
	if strings.TrimSpace(u.PublicBaseURL) == "" {
		missing = append(missing, "public base URL")
	}
	if len(missing) > 0 {
		return fmt.Errorf("S3 share settings missing: %s", strings.Join(missing, ", "))
	}
	endpoint, err := url.Parse(u.Endpoint)
	if err != nil || endpoint.Scheme == "" || endpoint.Host == "" {
		return fmt.Errorf("invalid S3 endpoint %q", u.Endpoint)
	}
	return nil
}

// ObjectKey builds the stable object key for a clip version and preset.
func (u *S3Uploader) ObjectKey(clipID, activeFile, preset string) string {
	stem := strings.TrimSuffix(path.Base(activeFile), path.Ext(activeFile))
	parts := []string{}
	if u.Prefix != "" {
		parts = append(parts, strings.Trim(u.Prefix, "/"))
	}
	parts = append(parts, Slugify(clipID), Slugify(Slugify(stem)+"-"+Slugify(preset))+".mp4")
	return strings.Join(parts, "/")
}

func (u *S3Uploader) PublicURL(key string) string {
	return strings.TrimRight(u.PublicBaseURL, "/") + "/" + escapeKeyPath(key)
}

func escapeKeyPath(key string) string {
	parts := strings.Split(key, "/")
	for i, p := range parts {
		parts[i] = url.PathEscape(p)
	}
	return strings.Join(parts, "/")
}

func hmacSHA256(key, data []byte) []byte {
	mac := hmac.New(sha256.New, key)
	mac.Write(data)
	return mac.Sum(nil)
}

func sha256Hex(data []byte) string {
	sum := sha256.Sum256(data)
	return hex.EncodeToString(sum[:])
}

// PutFile uploads path to key and returns the public URL.
func (u *S3Uploader) PutFile(ctx context.Context, filePath, key string) (string, error) {
	if err := u.Validate(); err != nil {
		return "", err
	}
	data, err := os.ReadFile(filePath)
	if err != nil {
		return "", err
	}
	return u.PutBytes(ctx, data, key, "video/mp4")
}

// PutBytes uploads data to key and returns the public URL. It is exported for
// tests and for future in-memory callers.
func (u *S3Uploader) PutBytes(ctx context.Context, data []byte, key, contentType string) (string, error) {
	endpoint, err := url.Parse(u.Endpoint)
	if err != nil {
		return "", err
	}
	basePath := strings.TrimRight(endpoint.Path, "/")
	objectPath := basePath + "/" + u.Bucket + "/" + key
	uURLCopy := *endpoint
	uURLCopy.Path = objectPath
	uURLCopy.RawQuery = ""

	now := time.Now()
	if u.Now != nil {
		now = u.Now()
	}
	now = now.UTC()
	amzDate := now.Format("20060102T150405Z")
	dateStamp := now.Format("20060102")
	payloadHash := sha256Hex(data)
	host := uURLCopy.Host
	canonicalURI := uURLCopy.EscapedPath()
	if canonicalURI == "" {
		canonicalURI = "/"
	}
	signedHeaders := "host;x-amz-content-sha256;x-amz-date"
	canonicalHeaders := "host:" + host + "\n" +
		"x-amz-content-sha256:" + payloadHash + "\n" +
		"x-amz-date:" + amzDate + "\n"
	canonicalRequest := strings.Join([]string{
		http.MethodPut,
		canonicalURI,
		"",
		canonicalHeaders,
		signedHeaders,
		payloadHash,
	}, "\n")
	scope := dateStamp + "/" + u.Region + "/s3/aws4_request"
	stringToSign := strings.Join([]string{
		"AWS4-HMAC-SHA256",
		amzDate,
		scope,
		sha256Hex([]byte(canonicalRequest)),
	}, "\n")
	kDate := hmacSHA256([]byte("AWS4"+u.SecretKey), []byte(dateStamp))
	kRegion := hmacSHA256(kDate, []byte(u.Region))
	kService := hmacSHA256(kRegion, []byte("s3"))
	kSigning := hmacSHA256(kService, []byte("aws4_request"))
	signature := hex.EncodeToString(hmacSHA256(kSigning, []byte(stringToSign)))
	auth := fmt.Sprintf("AWS4-HMAC-SHA256 Credential=%s/%s, SignedHeaders=%s, Signature=%s",
		u.AccessKey, scope, signedHeaders, signature)

	req, err := http.NewRequestWithContext(ctx, http.MethodPut, uURLCopy.String(), bytes.NewReader(data))
	if err != nil {
		return "", err
	}
	req.ContentLength = int64(len(data))
	req.Header.Set("Content-Type", contentType)
	req.Header.Set("X-Amz-Content-Sha256", payloadHash)
	req.Header.Set("X-Amz-Date", amzDate)
	req.Header.Set("Authorization", auth)
	client := u.Client
	if client == nil {
		client = &http.Client{Timeout: 10 * time.Minute}
	}
	resp, err := client.Do(req)
	if err != nil {
		return "", err
	}
	defer resp.Body.Close()
	if resp.StatusCode < 200 || resp.StatusCode >= 300 {
		body, _ := io.ReadAll(io.LimitReader(resp.Body, 2048))
		return "", fmt.Errorf("S3 upload failed: HTTP %d: %s", resp.StatusCode, strings.TrimSpace(string(body)))
	}
	return u.PublicURL(key), nil
}

// ShareKeyError is returned when settings cannot upload.
var ErrShareNotConfigured = errors.New("share upload is not configured")
