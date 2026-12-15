package main

import (
	"log"

	"github.com/metruzanca/clip/internal/clip"
)

func main() {
	log.SetPrefix("clipd: ")
	log.SetFlags(log.LstdFlags | log.Lmicroseconds)
	daemon, err := clip.NewDaemon(nil)
	if err != nil {
		log.Fatal(err)
	}
	if err := daemon.RunDaemon(); err != nil {
		log.Fatal(err)
	}
}
