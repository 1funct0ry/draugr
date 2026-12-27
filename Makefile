# Build and serve the draugr website. Run `make` to list the targets.

HOST     ?= 127.0.0.1
PORT     ?= 8000
DEV_PORT ?= 3000

.PHONY: help build serve dev clean

help:
	@echo "make build   build both sites into dist/"
	@echo "make serve   build, then serve dist/ at http://$(HOST):$(PORT)/"
	@echo "make dev     book only, with live reload, at http://localhost:$(DEV_PORT)/"
	@echo "make clean   remove the built sites"
	@echo
	@echo "Change a port with: make serve PORT=8080   or   make dev DEV_PORT=3001"

build:
	./scripts/build-pages.sh

serve: build
	python3 -m http.server --bind $(HOST) -d dist $(PORT)

dev:
	mdbook serve site --hostname localhost --port $(DEV_PORT) --open

clean:
	rm -rf dist site/book
