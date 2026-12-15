package clip

import (
	"context"
	"io"
	"net/http"
	"net/http/httptest"
	"strings"
	"testing"
	"time"
)

func TestS3PutBytes(t *testing.T) {
	var gotPath, gotBody, gotAuth, gotHash, gotDate string
	gotMethod := ""
	srv := httptest.NewServer(http.HandlerFunc(func(w http.ResponseWriter, r *http.Request) {
		gotMethod = r.Method
		gotPath = r.URL.Path
		body, _ := io.ReadAll(r.Body)
		gotBody = string(body)
		gotAuth = r.Header.Get("Authorization")
		gotHash = r.Header.Get("X-Amz-Content-Sha256")
		gotDate = r.Header.Get("X-Amz-Date")
		w.WriteHeader(http.StatusOK)
	}))
	defer srv.Close()

	up, err := NewS3Uploader(S3Config{
		Endpoint:      srv.URL,
		Region:        "us-east-1",
		Bucket:        "media",
		Prefix:        "clips",
		PublicBaseURL: "https://cdn.example.com",
	}, Secrets{S3AccessKey: "AKID", S3SecretKey: "SECRET"})
	if err != nil {
		t.Fatal(err)
	}
	up.Client = srv.Client()
	up.Now = func() time.Time { return time.Date(2026, 12, 15, 10, 0, 0, 0, time.UTC) }

	key := up.ObjectKey("Clip_2026-12-14_19-30-00_Overwatch-2", "Clip_2026-12-14_19-30-00_Overwatch-2_v2.mp4", "good")
	if key != "clips/Clip-2026-12-14-19-30-00-Overwatch-2/Clip-2026-12-14-19-30-00-Overwatch-2-v2-good.mp4" {
		t.Fatalf("key = %q", key)
	}
	url, err := up.PutBytes(context.Background(), []byte("data"), key, "video/mp4")
	if err != nil {
		t.Fatal(err)
	}
	if url != "https://cdn.example.com/"+key {
		t.Fatalf("url = %q", url)
	}
	if gotMethod != http.MethodPut {
		t.Fatalf("method = %q", gotMethod)
	}
	if gotPath != "/media/"+key {
		t.Fatalf("path = %q", gotPath)
	}
	if gotBody != "data" {
		t.Fatalf("body = %q", gotBody)
	}
	if gotHash != sha256Hex([]byte("data")) {
		t.Fatalf("payload hash = %q", gotHash)
	}
	if gotDate != "20261215T100000Z" {
		t.Fatalf("date = %q", gotDate)
	}
	if !strings.Contains(gotAuth, "Credential=AKID/20261215/us-east-1/s3/aws4_request") ||
		!strings.Contains(gotAuth, "SignedHeaders=host;x-amz-content-sha256;x-amz-date") {
		t.Fatalf("auth = %q", gotAuth)
	}
}

func TestS3PutFailureIncludesBody(t *testing.T) {
	srv := httptest.NewServer(http.HandlerFunc(func(w http.ResponseWriter, r *http.Request) {
		http.Error(w, "AccessDenied nope", http.StatusForbidden)
	}))
	defer srv.Close()
	up, err := NewS3Uploader(S3Config{
		Endpoint: srv.URL, Region: "us-east-1", Bucket: "media",
		PublicBaseURL: "https://cdn.example.com",
	}, Secrets{S3AccessKey: "AKID", S3SecretKey: "SECRET"})
	if err != nil {
		t.Fatal(err)
	}
	up.Client = srv.Client()
	_, err = up.PutBytes(context.Background(), []byte("x"), "clips/a.mp4", "video/mp4")
	if err == nil || !strings.Contains(err.Error(), "403") || !strings.Contains(err.Error(), "AccessDenied") {
		t.Fatalf("err = %v", err)
	}
}

func TestS3ValidateMissingFields(t *testing.T) {
	if _, err := NewS3Uploader(S3Config{}, Secrets{}); err == nil {
		t.Fatal("expected validation error")
	}
	_, err := NewS3Uploader(S3Config{
		Endpoint: "not a url", Bucket: "b", PublicBaseURL: "https://cdn.example.com",
	}, Secrets{S3AccessKey: "a", S3SecretKey: "b"})
	if err == nil || !strings.Contains(err.Error(), "invalid S3 endpoint") {
		t.Fatalf("err = %v", err)
	}
}
