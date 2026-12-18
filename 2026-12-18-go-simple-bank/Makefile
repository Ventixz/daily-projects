# Needs Go 1.24+ and a Postgres 16 you can reach. See LEARNING.md for setup.
export GOTOOLCHAIN := local
TEST_DATABASE_URL ?= postgres://simplebank:simplebank@localhost:5432/simple_bank_test?sslmode=disable
export TEST_DATABASE_URL

.PHONY: build test race vet run migrate-up migrate-down

build:
	go build -o bin/server ./cmd/server

vet:
	go vet ./...
	@test -z "$$(gofmt -l .)" || (gofmt -l . && exit 1)

# REQUIRE_DB=1 makes the database tests fail instead of skipping when
# Postgres isn't there.
test: vet
	REQUIRE_DB=1 go test -count=1 ./...

race:
	REQUIRE_DB=1 go test -count=1 -race ./...

run: build
	./bin/server

migrate-up: build
	./bin/server migrate up

migrate-down: build
	./bin/server migrate down
