// Test-only oracle. Uses the actual Go time package, with no translated decoder.
package main

import (
	"encoding/json"
	"fmt"
	"io"
	"os"
	"time"
)

type request struct {
	Data       []byte   `json:"data"`
	Timestamps []string `json:"timestamps"`
	Local      bool     `json:"local"`
	ChangeTZ   *string  `json:"change_tz"`
	Lookup     bool     `json:"lookup"`
}

type lookup struct {
	Offset int      `json:"offset"`
	Name   []uint16 `json:"name"`
}

type response struct {
	Valid     bool       `json:"valid"`
	Formatted [][]uint16 `json:"formatted"`
	Lookups   []lookup   `json:"lookups,omitempty"`
}

func main() {
	if err := run(os.Stdin, os.Stdout); err != nil {
		fmt.Fprintln(os.Stderr, err)
		os.Exit(1)
	}
}

func run(input io.Reader, output io.Writer) error {
	var req request
	if err := json.NewDecoder(input).Decode(&req); err != nil {
		return err
	}
	location := time.Local
	if !req.Local {
		var err error
		location, err = time.LoadLocationFromTZData("fixture", req.Data)
		if err != nil {
			return json.NewEncoder(output).Encode(response{Valid: false})
		}
	}
	result := response{Valid: true, Formatted: make([][]uint16, 0, len(req.Timestamps))}
	for i, text := range req.Timestamps {
		stamp, err := time.Parse(time.RFC3339Nano, text)
		if err != nil {
			return err
		}
		var bytes []uint16
		for _, b := range []byte(stamp.In(location).Format("2006-01-02 15:04:05 MST")) {
			bytes = append(bytes, uint16(b))
		}
		result.Formatted = append(result.Formatted, bytes)
		if req.Lookup {
			name, offset := stamp.In(location).Zone()
			raw := make([]uint16, 0, len(name))
			for _, b := range []byte(name) {
				raw = append(raw, uint16(b))
			}
			result.Lookups = append(result.Lookups, lookup{Offset: offset, Name: raw})
		}
		// First output initializes Local. Changing TZ must not refresh it.
		if i == 0 && req.ChangeTZ != nil {
			if err := os.Setenv("TZ", *req.ChangeTZ); err != nil {
				return err
			}
		}
	}
	return json.NewEncoder(output).Encode(result)
}
