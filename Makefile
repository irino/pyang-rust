YANG_DIR := examples/goflowd/yang
GENERATED := examples/goflowd/src/generated.rs

.PHONY: venv generate lint test

# Python interpreter used for everything below. Override it to use another
# one, e.g. `make PYTHON=python3.14 venv`.
PYTHON ?= python3
VENV   ?= .venv

# Create a virtual environment with the plugin and pyang installed. Use it
# with `make PYTHON=$(VENV)/bin/python generate test`, or activate it first.
venv:
	$(PYTHON) -m venv $(VENV)
	$(VENV)/bin/python -m pip install --upgrade pip
	$(VENV)/bin/python -m pip install -e ./generator

# Regenerate the committed example output from the YANG modules.
generate:
	$(PYTHON) -m pyang --lax-quote-checks -p $(YANG_DIR) -f rust-serde \
	  $(YANG_DIR)/ietf-ipfix-psamp.yang $(YANG_DIR)/goflowd.yang -o $(GENERATED)

lint:
	cargo fmt --all -- --check
	cargo clippy --workspace --all-targets -- -D warnings

test:
	$(PYTHON) -m unittest discover -s generator/tests -v
	cargo test --workspace
