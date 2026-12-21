.DEFAULT_GOAL := help

# In positional mode the rest of the command line is a message, even if a
# word names a target. Never expand the message as Make code or shell syntax.
ifeq ($(firstword $(value MAKECMDGOALS)),git-push)
push_words := $(wordlist 2,$(words $(value MAKECMDGOALS)),$(value MAKECMDGOALS))
ifeq ($(origin COMMENT),command line)
ifneq ($(strip $(push_words)),)
$(error Supply either a positional message or COMMENT, not both)
endif
override export PREDIQ_COMMIT_MESSAGE := $(value COMMENT)
else
override export PREDIQ_COMMIT_MESSAGE := $(push_words)
endif
ifeq ($(strip $(PREDIQ_COMMIT_MESSAGE)),)
$(error Usage: make git-push "Your commit message")
endif
.PHONY: git-push
.SUFFIXES:
git-push:
	pwsh -NoProfile -File scripts/git-push.ps1
.DEFAULT: ;
else

HEADLESS ?= 0
URL ?=
OUT ?= target/recording
SNAPSHOT ?= $(OUT)/snapshot.json
QUERY ?= $(OUT)/query.json
ANSWER ?= $(OUT)/answer.json
LLM_URL ?= http://127.0.0.1:8080/v1
HINT ?=
LOG ?=

browser_args = $(if $(filter 1 true yes,$(HEADLESS)),--headless) $(if $(URL),--url "$(URL)")
replay_cmd = cargo run --locked --example replay --

.PHONY: help rust csharp firefox snapshot record replay verify propose demo build test test-browser lint check

# GNU Make sets MAKE_TERMOUT when stdout is a terminal.
ifneq ($(MAKE_TERMOUT),)
ifeq ($(NO_COLOR),)
help_color = $(shell printf '\033[1;$(1)m%s\033[0m' '$(2)')
endif
endif
help_color ?= $(2)

define usage
PrediQ  |  make TARGET [NAME=value ...]

  Browser demos
    rust           Run the Rust customer workflow in Chrome
    csharp         Run the C# customer workflow in Chrome
    python         Run the Python customer workflow in Chrome
    python-wheel   Build the Windows x64 wheel in target/python-feed
    test-python    Run offline, headless and clean Python consumer tests
    csharp-consumer Pack and test the Windows x64 SDK in a clean NuGet consumer
    pack-csharp    Build the five-package Windows x64 ZIP under target/
    test-packages  Build the ZIP and test all five packages in fresh projects
    cdp-gates      Run Rust and packaged C# gates with Chrome or PREDIQ_CHROME
    firefox        Run Rust with Firefox and geckodriver
    Add HEADLESS=1 to hide the window or URL=https://example.com/ to inspect a site

  Snapshots and replay
    snapshot       Run the offline Rust customer example
    demo           Verify the bundled Alex query and answer offline
    record         Capture URL into a new OUT directory (default target/recording)
    replay         Print query results from OUT without launching a browser
    verify         Compare results with the recorded answer in OUT
    propose        Ask a local model (LLM_URL) for a query that verifies against ANSWER
                   Add LOG=runs.jsonl to append each run as a training trajectory
    Override SNAPSHOT, QUERY or ANSWER to use individual JSON files

  Performance and conformance
    benchmark      Compare 50 local cases in Chrome (uv, Python 3.12)
    benchmark-scale Measure native CDP on up to 100,000 elements
    benchmark-real Time read-only link queries on URL (default https://example.com/)
    explain        Print a local Chrome query plan and warm timing as JSON
    conformance    Run offline and headless Rust and C# checks

  Development
    build          Build the Rust workspace and C# demo
    test           Run Rust workspace tests without a browser
    test-browser   Run headless Chrome checks in Rust and C#
    test-windows-stress  Repeat UIA waits and check native handles and subscriptions
    lint           Check Rust formatting and Clippy warnings
    check          Run build, test and lint
    $(call help_color,32,test-all)       Run Windows x64 build, lint, Chrome, SDK and desktop tests
    $(call help_color,33,git-push) "message"  Stage all, commit local-dev, push to main and sync local main
    help           Show this list (also the default)

  Examples
    make rust
    make csharp HEADLESS=1 URL=https://example.com/
    make record URL=https://example.com/ OUT=target/example
    make verify OUT=target/example
    make replay OUT=target/example QUERY=proposal.json
    make propose SNAPSHOT=conformance/customers.json ANSWER=conformance/alex.answer.json
endef

help:
	$(info $(usage))
	@echo

.PHONY: python python-wheel test-python
PYTHON_WHEEL := target/python-feed/prediq-0.3.0-py3-none-win_amd64.whl
PYTHON_RUN := uv run --no-cache --no-project --isolated --python 3.12 --with $(PYTHON_WHEEL) python

python-wheel:
	uv build --wheel sdk/python --out-dir "$(abspath target/python-feed)"

python: python-wheel
	$(PYTHON_RUN) examples/python/customer.py $(if $(filter 1 true yes,$(HEADLESS)),--headless)

test-python: python-wheel
	$(PYTHON_RUN) -m unittest discover -s sdk/python/tests -v

rust:
	cargo run --locked --example browser -- $(browser_args)

csharp:
	dotnet run --project examples/csharp -- $(browser_args)

.PHONY: csharp-consumer
csharp-consumer:
	pwsh -NoProfile -File sdk/csharp/Test-Consumer.ps1

.PHONY: pack-csharp test-packages cdp-gates test-cdp
pack-csharp:
	pwsh -NoProfile -File sdk/csharp/Pack.ps1

test-packages: pack-csharp
	pwsh -NoProfile -File sdk/csharp/Test-Packages.ps1

test-cdp:
	cargo test --locked -p prediq-browser --lib --tests -- --include-ignored --test-threads=1
	cargo run --quiet --locked -p prediq-browser --example browser -- --headless

cdp-gates: test-cdp
	$(MAKE) csharp-consumer

firefox:
	cargo run --locked --example browser -- --firefox $(browser_args)

snapshot:
	cargo run --locked --example customer

demo:
	$(replay_cmd) conformance/customers.json conformance/alex.query.json conformance/alex.answer.json

record:
	$(if $(strip $(URL)),,$(error Supply URL, for example make record URL=https://example.com/))
	cargo run --locked --example record -- "$(URL)" "$(OUT)"

replay:
	$(replay_cmd) "$(SNAPSHOT)" "$(QUERY)"

verify:
	$(replay_cmd) "$(SNAPSHOT)" "$(QUERY)" "$(ANSWER)"

propose:
	cargo run --quiet --locked -p prediq-assist --example propose -- "$(SNAPSHOT)" "$(ANSWER)" --url "$(LLM_URL)" $(if $(HINT),--hint "$(HINT)") $(if $(LOG),--log "$(LOG)") --verbose

build:
	cargo build --locked --workspace
	dotnet build examples/csharp

test:
	cargo test --locked --workspace

.PHONY: test-csharp
test-browser:
	cargo test --locked -p prediq-browser --test chrome --test actions --test select -- --ignored
	$(MAKE) test-csharp

test-csharp:
	dotnet run --project examples/csharp -- --headless --check-reads --check-replay --check-actions

# Keep browser sessions, desktop fixtures and native rebuilds sequential.
.PHONY: test-all test-windows-stress
test-windows-stress:
	dotnet run --project conformance/native-csharp -- windows rust stress

INTEROP_RUN := uv run --no-cache --no-project --isolated --python 3.12 --with $(PYTHON_WHEEL) --with-requirements benchmarks/requirements.txt python
test-all:
	python conformance/skills.py
	$(MAKE) -j1 check
	$(MAKE) test-cdp
	$(MAKE) test-csharp
	$(MAKE) test-python
	$(INTEROP_RUN) conformance/native_python.py -v
	$(INTEROP_RUN) conformance/playwright_locator.py -v
	$(INTEROP_RUN) examples/python/interop.py
	dotnet run --project conformance/playwright-csharp
	dotnet run --project conformance/native-csharp -- selenium windows rust python $(PYTHON_WHEEL)
	dotnet run --project conformance/winforms
	$(MAKE) test-packages
	@echo All local checks passed.

lint:
	cargo fmt --all --check
	cargo clippy --locked --workspace --all-targets -- -D warnings

check: build test lint

.PHONY: benchmark benchmark-real explain conformance
BENCH_PY := target/bench-env/$(if $(filter Windows_NT,$(OS)),Scripts/python.exe,bin/python)

$(BENCH_PY):
	uv venv target/bench-env --python 3.12

benchmark: export PREDIQ_BENCH_BUILD := debug
benchmark: $(BENCH_PY)
	cargo build --locked -p prediq-native
	uv pip install --python $(BENCH_PY) -r benchmarks/requirements.txt
	$(BENCH_PY) benchmarks/run.py

.PHONY: benchmark-scale
benchmark-scale:
	cargo build --quiet --locked --example scale
	cargo run --quiet --locked --example scale > target/scale.json
	@echo Results in target/scale.json

benchmark-real:
	cargo run --locked --example benchmark -- "$(or $(URL),https://example.com/)"

explain:
	cargo run --quiet --locked --example benchmark

conformance: test test-browser
endif
