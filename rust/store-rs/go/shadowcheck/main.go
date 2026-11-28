// Exercise the generated shadow against the unchanged recorded input boundary.
package main

import (
	"bufio"
	"encoding/json"
	"fmt"
	"os"
	shadow "rust-anything.local/store_rs/shadow"
)

func main() {
	file, err := os.Open(os.Args[1])
	if err != nil {
		panic(err)
	}
	defer file.Close()
	scanner := bufio.NewScanner(file)
	scanner.Buffer(make([]byte, 4096), 16<<20)
	for scanner.Scan() {
		var item struct {
			Args  []string `json:"args"`
			Error *string  `json:"error"`
		}
		if err := json.Unmarshal(scanner.Bytes(), &item); err != nil {
			panic(err)
		}
		_, err := shadow.Scenario(item.Args[0])
		if item.Error != nil {
			if err == nil || err.Error() != *item.Error {
				panic(fmt.Sprintf("recorded error changed: %v", err))
			}
		} else if err != nil {
			panic(err)
		}
	}
	if err := scanner.Err(); err != nil {
		panic(err)
	}
	fmt.Printf("{\"calls\":%d,\"mismatches\":%d}\n", shadow.Calls.Load(), shadow.Mismatches.Load())
}
