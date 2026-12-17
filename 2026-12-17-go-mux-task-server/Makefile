.PHONY: test race e2e vet run build clean

test: vet
	go test -race -count=1 ./...

vet:
	gofmt -l . | (! grep .) && go vet ./...

e2e:
	./tests/e2e.sh

run:
	go run . -addr localhost:8080

build:
	go build -o bin/taskserver .

clean:
	rm -rf bin
