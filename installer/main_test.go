package main

import (
	"archive/zip"
	"bytes"
	"crypto/sha256"
	"encoding/json"
	"fmt"
	"io"
	"net/http"
	"os"
	"path/filepath"
	"testing"
)

type fixtureTransport map[string][]byte

func (files fixtureTransport) RoundTrip(req *http.Request) (*http.Response, error) {
	data, ok := files[req.URL.String()]
	if !ok {
		return nil, fmt.Errorf("unexpected download: %s", req.URL)
	}
	return &http.Response{StatusCode: 200, Body: io.NopCloser(bytes.NewReader(data)), Header: make(http.Header)}, nil
}
func TestFreshInstallRepairAndFailedVerification(t *testing.T) {
	sum := func(b []byte) string { return fmt.Sprintf("%x", sha256.Sum256(b)) }
	launcher, core, shader := []byte("launcher"), []byte("core"), []byte("shader")
	var archive bytes.Buffer
	z := zip.NewWriter(&archive)
	w, e := z.Create("shader-replace/test.dxil")
	if e != nil {
		t.Fatal(e)
	}
	if _, e = w.Write(shader); e != nil {
		t.Fatal(e)
	}
	if e = z.Close(); e != nil {
		t.Fatal(e)
	}
	m := manifest{Schema: 1, Version: "1.0.2", Tag: "live-1-1", Launcher: sum(launcher), Core: sum(core), Base: pack{SHA256: sum(archive.Bytes()), Members: map[string]string{"shader-replace/test.dxil": sum(shader)}}}
	info, e := json.Marshal(m)
	if e != nil {
		t.Fatal(e)
	}
	prefix := "https://raw.githubusercontent.com/" + repository + "/" + m.Tag + "/"
	files := fixtureTransport{manifestURL: info, prefix + "release/Whiskey.exe": launcher, prefix + "release/vodka.exe": core, prefix + "installer/runtime-base.zip": archive.Bytes()}
	old := httpClient
	httpClient = &http.Client{Transport: files}
	t.Cleanup(func() { httpClient = old })
	root := t.TempDir()
	if e = update(root); e != nil {
		t.Fatal(e)
	}
	path := filepath.Join(root, "run", "vodka.exe")
	if hashFile(path) != m.Core {
		t.Fatal("runtime missing")
	}
	delete(files, prefix+"release/Whiskey.exe")
	delete(files, prefix+"installer/runtime-base.zip")
	if e = os.WriteFile(path, []byte("damaged"), 0600); e != nil {
		t.Fatal(e)
	}
	if e = update(root); e != nil {
		t.Fatal(e)
	}
	if hashFile(path) != m.Core {
		t.Fatal("repair failed")
	}
	if e = os.WriteFile(path, []byte("existing"), 0600); e != nil {
		t.Fatal(e)
	}
	files[prefix+"release/vodka.exe"] = []byte("bad download")
	if e = update(root); e == nil {
		t.Fatal("accepted a corrupt download")
	}
	if hashFile(path) != sum([]byte("existing")) {
		t.Fatal("changed a file before verification")
	}
}
