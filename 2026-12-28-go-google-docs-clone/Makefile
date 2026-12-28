.PHONY: run build test

run: build
	./bin/docs

build:
	go build -o bin/docs .

test: build
	go vet ./...
	go test ./ot
	go test -race . ./store
	node --test --test-timeout=60000 test/*.test.mjs
