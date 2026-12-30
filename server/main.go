// Command quple-server is the central rendezvous service for Quple
// (meet.quineglobal.com).
//
// Everyone signs in with Quine (login.quineglobal.com), the one identity
// server, and is known by their Quine username. Signed-in clients announce
// themselves, keep a contact list, place calls, and poll for calls placed to
// them. Calls happen on this deployment's own Jitsi Meet server (DEFAULT_JITSI),
// and this server just tells both sides where to go. The meeting itself (media,
// chat, etc.) happens entirely inside Jitsi Meet, which this server never
// talks to.
//
// Configuration (environment):
//
//	ADDR           listen address (default :8080)
//	ISSUER         Quine identity server whose access tokens are accepted
//	               (default https://login.quineglobal.com/realms/public)
//	CLIENT_ID      app the tokens must be issued to (default quple)
//	DEFAULT_JITSI  the Jitsi Meet server every call happens on (required; your own)
//	SERVER_NAME    this server's name in call notifications, like quple.example.com
//	               (optional)
//	DATA_DIR       contacts and notification topics (default ./data)
//	NTFY_URL       ntfy server for call notifications to closed apps (optional)
//	NTFY_TOKEN     token that may publish to quple_* topics there
package main

import (
	"log"
	"net/http"
	"os"
	"path/filepath"
)

func main() {
	addr := envOr("ADDR", ":8080")
	issuer := envOr("ISSUER", "https://login.quineglobal.com/realms/public")
	dataDir := envOr("DATA_DIR", "data")
	jitsiURL, err := normalizeJitsiURL(os.Getenv("DEFAULT_JITSI"))
	if err != nil {
		log.Fatalf("DEFAULT_JITSI: %v", err)
	}

	if err := os.MkdirAll(dataDir, 0o700); err != nil {
		log.Fatal(err)
	}
	contacts, err := LoadContacts(filepath.Join(dataDir, "contacts.json"))
	if err != nil {
		log.Fatal(err)
	}

	topics, err := LoadTopics(filepath.Join(dataDir, "ntfy-topics.json"))
	if err != nil {
		log.Fatal(err)
	}

	app := &App{
		verifier: NewVerifier(issuer, envOr("CLIENT_ID", "quple")),
		issuer:   issuer,
		name:     os.Getenv("SERVER_NAME"),
		store:    NewStore(),
		contacts: contacts,
		jitsiURL: jitsiURL,
		topics:   topics,
		notifier: NewNotifier(os.Getenv("NTFY_URL"), os.Getenv("NTFY_TOKEN")),
	}
	if app.notifier.Enabled() {
		log.Printf("call notifications through %s", app.notifier.url)
	}
	mux := http.NewServeMux()
	app.Routes(mux)
	mux.HandleFunc("/healthz", withCORS(func(w http.ResponseWriter, r *http.Request) {
		w.Write([]byte("ok"))
	}))

	log.Printf("quple-server listening on %s, accepting tokens from %s, calls on %s", addr, issuer, jitsiURL)
	log.Fatal(http.ListenAndServe(addr, mux))
}

func envOr(key, fallback string) string {
	if v := os.Getenv(key); v != "" {
		return v
	}
	return fallback
}
