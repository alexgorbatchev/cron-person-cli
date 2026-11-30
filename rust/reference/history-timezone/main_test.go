package main

import (
	"bytes"
	"encoding/binary"
	"encoding/json"
	"errors"
	"io"
	"os"
	"strings"
	"testing"
	"time"
)

func fixedData() []byte {
	data := make([]byte, 44)
	copy(data, "TZif")
	binary.BigEndian.PutUint32(data[36:40], 1)
	binary.BigEndian.PutUint32(data[40:44], 6)
	data = binary.BigEndian.AppendUint32(data, 3601)
	data = append(data, 0, 0)
	return append(data, []byte("RAW-\xff\x00")...)
}

func input(t *testing.T, req request) io.Reader {
	t.Helper()
	data, err := json.Marshal(req)
	if err != nil {
		t.Fatal(err)
	}
	return bytes.NewReader(data)
}

func TestRawByteProtocolAndFirstUse(t *testing.T) {
	t.Setenv("TZ", "UTC")
	change := "Pacific/Honolulu"
	req := request{Data: fixedData(), Timestamps: []string{"2020-01-01T00:00:00Z", "2020-01-01T00:00:01Z"}, ChangeTZ: &change, Lookup: true}
	var output bytes.Buffer
	if err := run(input(t, req), &output); err != nil {
		t.Fatal(err)
	}
	var got response
	if err := json.Unmarshal(output.Bytes(), &got); err != nil {
		t.Fatal(err)
	}
	if !got.Valid || len(got.Formatted) != 2 {
		t.Fatalf("response: %+v", got)
	}
	if len(got.Lookups) != 2 {
		t.Fatalf("lookup response: %+v", got.Lookups)
	}
	for _, info := range got.Lookups {
		if info.Offset != 3601 || !bytes.Equal(uint16Bytes(info.Name), []byte("RAW-\xff")) {
			t.Fatalf("lookup response: %+v", info)
		}
	}
	for i, want := range []string{"2020-01-01 01:00:01 RAW-\xff", "2020-01-01 01:00:02 RAW-\xff"} {
		var raw []byte
		for _, b := range got.Formatted[i] {
			raw = append(raw, byte(b))
		}
		if string(raw) != want {
			t.Fatalf("formatted row %d: %q, want %q", i, raw, want)
		}
	}
	if os.Getenv("TZ") != change {
		t.Fatal("first-output environment change was not applied")
	}
}

func uint16Bytes(values []uint16) []byte {
	result := make([]byte, len(values))
	for i, value := range values {
		result[i] = byte(value)
	}
	return result
}

func TestLocalAndProtocolErrors(t *testing.T) {
	// Keep this wrapper test independent of real host local files and environment.
	previous := time.Local
	time.Local = time.UTC
	t.Cleanup(func() { time.Local = previous })
	var output bytes.Buffer
	if err := run(input(t, request{Local: true, Timestamps: []string{"2020-01-01T00:00:00Z"}}), &output); err != nil {
		t.Fatal(err)
	}
	if !strings.Contains(output.String(), `"valid":true`) {
		t.Fatalf("local response: %s", output.String())
	}
	output.Reset()
	if err := run(input(t, request{Data: []byte("invalid")}), &output); err != nil || output.String() != "{\"valid\":false,\"formatted\":null}\n" {
		t.Fatalf("invalid TZif response: %s, %v", output.String(), err)
	}
	invalid := "bad\x00value"
	for _, req := range []request{
		{Local: true, Timestamps: []string{"bad date"}},
		{Local: true, Timestamps: []string{"2020-01-01T00:00:00Z"}, ChangeTZ: &invalid},
	} {
		if err := run(input(t, req), io.Discard); err == nil {
			t.Fatalf("request unexpectedly accepted: %+v", req)
		}
	}
	if err := run(strings.NewReader("{"), io.Discard); err == nil {
		t.Fatal("malformed request accepted")
	}
	want := errors.New("output closed")
	if err := run(input(t, request{Local: true}), failedWriter{want}); !errors.Is(err, want) {
		t.Fatalf("output error = %v, want %v", err, want)
	}
}

func TestMainProtocolEntryPoint(t *testing.T) {
	files := make([]*os.File, 2)
	for i := range files {
		file, err := os.CreateTemp(t.TempDir(), "oracle-")
		if err != nil {
			t.Fatal(err)
		}
		files[i] = file
		t.Cleanup(func() {
			if err := file.Close(); err != nil {
				t.Error(err)
			}
		})
	}
	if err := json.NewEncoder(files[0]).Encode(request{Data: fixedData()}); err != nil {
		t.Fatal(err)
	}
	if _, err := files[0].Seek(0, io.SeekStart); err != nil {
		t.Fatal(err)
	}
	stdin, stdout := os.Stdin, os.Stdout
	os.Stdin, os.Stdout = files[0], files[1]
	t.Cleanup(func() { os.Stdin, os.Stdout = stdin, stdout })
	main()
	if _, err := files[1].Seek(0, io.SeekStart); err != nil {
		t.Fatal(err)
	}
	var got response
	if err := json.NewDecoder(files[1]).Decode(&got); err != nil || !got.Valid || len(got.Formatted) != 0 {
		t.Fatalf("entry point response: %+v, %v", got, err)
	}
}

type failedWriter struct{ err error }

func (w failedWriter) Write([]byte) (int, error) { return 0, w.err }
