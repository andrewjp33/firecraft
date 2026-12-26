# FireCraft build shortcuts. Run `make help` for the list; plain `make` builds the Linux and
# Windows debug apps into dist/.
#
# Requirements: Rust (rustup) for everything; `sudo apt install mingw-w64` for Windows builds;
# a Mac with the Xcode command line tools for the macOS app (`make check-macos` runs anywhere);
# `cargo install trunk` + `rustup target add wasm32-unknown-unknown` + `rustup component add
# rust-src` + Node.js (npx) for the web build.
# Optional: `cargo install sccache` (or the distro package) caches compiled crates outside
# target/, so even `make distclean` doesn't mean recompiling every dependency; it's used
# automatically when installed.

# rustup installs into ~/.cargo/bin; make it work even if that isn't on the shell's PATH.
export PATH := $(HOME)/.cargo/bin:$(PATH)
ifneq ($(shell command -v sccache 2>/dev/null),)
export RUSTC_WRAPPER ?= sccache
endif
CARGO ?= cargo
WIN_TARGET := x86_64-pc-windows-gnu
# The release downloads' Windows build (MSVC toolchain).
MSVC_TARGET := x86_64-pc-windows-msvc
WASM_TARGET := wasm32-unknown-unknown
# FireCraft's own packages: `make clean` removes only these, keeping compiled dependencies.
OWN_PACKAGES := firecraft firecraft-web firecraft-ui-egui firecraft-engine firecraft-io firecraft-doc firecraft-raster firecraft-fwpng firecraft-wasm-libc
# Fireworks documents to compare against (make parity).
REF_DIR ?= ../ref_fw_images
# Each `make parity` run gets its own folder here (date, time, commit), with index.html pages.
PARITY_RUNS ?= ../parity_runs
# The latest run is also copied here (replaced each run).
PARITY_OUT ?= target/parity
# How many of the newest runs keep their comparison images (older runs keep their tables).
PARITY_KEEP ?= 10
DIST := dist
# Removes test and example programs older than the newest app (never fails a build).
PRUNE = @if command -v python3 >/dev/null; then python3 scripts/prune_target.py $(1) || true; fi

.PHONY: all help build release run windows windows-release windows-msvc windows-msvc-release macos macos-release check-macos web web-debug web-debug-single web-serve test lint check parity prune clean distclean size

all: build windows

help:
	@echo "FireCraft make targets (binaries are copied to $(DIST)/):"
	@echo "  make                  Linux + Windows debug builds"
	@echo "  make build            Linux debug build      -> $(DIST)/linux/firecraft"
	@echo "  make windows          Windows debug build    -> $(DIST)/windows/firecraft.exe"
	@echo "  make release          Linux optimized build  -> $(DIST)/linux-release/firecraft"
	@echo "  make windows-release  Windows optimized      -> $(DIST)/windows-release/firecraft.exe"
	@echo "  make windows-msvc     Windows debug, MSVC    -> $(DIST)/windows-msvc/firecraft.exe (cargo-xwin)"
	@echo "  make windows-msvc-release  as the downloads  -> $(DIST)/windows-msvc-release/firecraft.exe"
	@echo "  make macos            macOS debug app (on a Mac) -> $(DIST)/macos/FireCraft.app"
	@echo "  make macos-release    macOS universal app, Apple silicon + Intel (on a Mac) -> $(DIST)/macos-release/"
	@echo "  make check-macos      Check the macOS app compiles (works on Linux; no Mac needed)"
	@echo "  make web              Browser build (trunk)  -> $(DIST)/web/"
	@echo "  make web-debug        Browser debug build (dev profile, function names; larger)"
	@echo "  make web-debug-single One-file browser debug build, opens from disk -> $(DIST)/web-single/firecraft.html"
	@echo "  make web-serve        Serve the browser build at http://127.0.0.1:8766"
	@echo "  make run [FILE=x.png] Build and run (debug), optionally opening a file"
	@echo "  make test             Run all tests"
	@echo "  make lint             Clippy (lint) check"
	@echo "  make check            Tests + lint + Windows/macOS/web compile checks"
	@echo "  make parity           Compare renders with Fireworks for files in REF_DIR ($(REF_DIR))"
	@echo "  make prune            Remove outdated test and example programs (builds and tests do it too)"
	@echo "  make clean            Remove FireCraft's own build outputs, keep compiled dependencies"
	@echo "  make distclean        Remove everything (target/ and $(DIST)/): next build is a full one"
	@echo "  make size             Show how much space the build outputs use"

build:
	$(CARGO) build -p firecraft
	@mkdir -p $(DIST)/linux
	@cp target/debug/firecraft $(DIST)/linux/firecraft
	@echo "Built: $(DIST)/linux/firecraft"
	$(call PRUNE,target/debug)

release:
	$(CARGO) build --release -p firecraft
	@mkdir -p $(DIST)/linux-release
	@cp target/release/firecraft $(DIST)/linux-release/firecraft
	@echo "Built: $(DIST)/linux-release/firecraft"

run: build
	./$(DIST)/linux/firecraft $(FILE)

windows:
	scripts/build-windows.sh
	@mkdir -p $(DIST)/windows
	@cp target/$(WIN_TARGET)/debug/firecraft.exe $(DIST)/windows/firecraft.exe
	@echo "Built: $(DIST)/windows/firecraft.exe (copy it to a Windows PC; no other files needed)"
	$(call PRUNE,target/$(WIN_TARGET)/debug)

windows-release:
	scripts/build-windows.sh --release
	@mkdir -p $(DIST)/windows-release
	@cp target/$(WIN_TARGET)/release/firecraft.exe $(DIST)/windows-release/firecraft.exe
	@echo "Built: $(DIST)/windows-release/firecraft.exe"

# The MSVC toolchain, as the release workflow builds the downloads (on Windows); from Linux
# with cargo-xwin (see the script for the one-time setup).
windows-msvc:
	scripts/build-windows-msvc.sh
	@mkdir -p $(DIST)/windows-msvc
	@cp target/$(MSVC_TARGET)/debug/firecraft.exe $(DIST)/windows-msvc/firecraft.exe
	@echo "Built: $(DIST)/windows-msvc/firecraft.exe"

windows-msvc-release:
	scripts/build-windows-msvc.sh --release
	@mkdir -p $(DIST)/windows-msvc-release
	@cp target/$(MSVC_TARGET)/release/firecraft.exe $(DIST)/windows-msvc-release/firecraft.exe
	@echo "Built: $(DIST)/windows-msvc-release/firecraft.exe"

# macOS: FireCraft.app, signed (ad hoc, or with MACOS_SIGN_IDENTITY's Developer ID). Needs a
# Mac with the Xcode command line tools. The release build is universal (Apple silicon and
# Intel in one app); ARCH=arm64|x86_64|universal picks one (debug default: this Mac's own).
macos:
	bash scripts/build-macos.sh $(if $(ARCH),--arch $(ARCH))

macos-release:
	bash scripts/build-macos.sh --release $(if $(ARCH),--arch $(ARCH))

# From Linux too: type-checks both Mac targets (linking needs Apple's SDK, i.e. a Mac).
check-macos:
	bash scripts/check-macos.sh

# The browser build is two builds; the page loads whichever the browser can run (support.js
# decides; see apps/firecraft-web/post_build.py):
# - modern (index.html -> dist/web): WebAssembly with the features Rust uses by default.
# - legacy (legacy.html -> target/web-legacy, then copied to dist/web/legacy): plain "MVP"
#   WebAssembly for older browsers such as Safari 13, which lack bulk memory, sign extension,
#   reference types, multi-value or non-trapping float conversion. Rust's prebuilt standard
#   library uses those, so it's rebuilt from source (-Zbuild-std; `rustup component add
#   rust-src`); RUSTC_BOOTSTRAP lets stable Rust do that. Its own target folder keeps the two
#   sets of flags from rebuilding over each other.
# Both keep the builder's home folder out of the paths embedded in the build.
WEB_REMAP := --remap-path-prefix=$(HOME)=~
WEB_ENV := RUSTFLAGS="$(WEB_REMAP)"
WEB_LEGACY_ENV := RUSTFLAGS="$(WEB_REMAP) -Ctarget-cpu=mvp" RUSTC_BOOTSTRAP=1 \
	CARGO_UNSTABLE_BUILD_STD=std,panic_abort CARGO_TARGET_DIR=$(CURDIR)/target/wasm-legacy
WEB_LEGACY_BUILD = cd apps/firecraft-web && $(WEB_LEGACY_ENV) trunk build legacy.html $(1) --dist ../../target/web-legacy

web:
	@command -v trunk >/dev/null || { echo "trunk not found: cargo install trunk"; exit 1; }
	python3 apps/firecraft-web/fetch_fonts.py
	$(call WEB_LEGACY_BUILD,--release)
	cd apps/firecraft-web && $(WEB_ENV) trunk build --release

web-debug:
	@command -v trunk >/dev/null || { echo "trunk not found: cargo install trunk"; exit 1; }
	python3 apps/firecraft-web/fetch_fonts.py
	$(call WEB_LEGACY_BUILD,)
	cd apps/firecraft-web && $(WEB_ENV) trunk build

# The debug build as one HTML file with everything inside (the .wasm as base64), which a
# browser opens straight from disk, no web server needed. Modern build only (no legacy one),
# so it needs a browser with the modern build's WebAssembly features. Trunk builds into
# target/web-single, then single_file.py packs that into the one file.
web-debug-single:
	@command -v trunk >/dev/null || { echo "trunk not found: cargo install trunk"; exit 1; }
	cd apps/firecraft-web && $(WEB_ENV) FIRECRAFT_WEB_SINGLE=1 trunk build --dist ../../target/web-single
	python3 apps/firecraft-web/single_file.py target/web-single $(DIST)/web-single/firecraft.html

# The legacy build is made once at the start; trunk serve rebuilds only the modern one on changes.
web-serve:
	@command -v trunk >/dev/null || { echo "trunk not found: cargo install trunk"; exit 1; }
	python3 apps/firecraft-web/fetch_fonts.py
	$(call WEB_LEGACY_BUILD,--release)
	cd apps/firecraft-web && $(WEB_ENV) trunk serve --release

# The examples are only checked: linking all of them takes 7 GB and several minutes.
test:
	$(CARGO) test --workspace --lib --bins --tests
	$(CARGO) test --workspace --doc
	$(CARGO) check --workspace --examples
	$(call PRUNE,target/debug)

lint:
	$(CARGO) clippy --workspace

check: test lint check-macos
	$(CARGO) check -p firecraft --target $(WIN_TARGET)
	$(CARGO) check -p firecraft-web --target $(WASM_TARGET)

parity:
	@mkdir -p $(PARITY_RUNS)
	@commit=$$(git rev-parse --short HEAD 2>/dev/null || echo nogit); \
	if [ -n "$$(git status --porcelain --untracked-files=no 2>/dev/null)" ]; then commit="$$commit+changes"; fi; \
	run=$$(date +%Y-%m-%d_%H%M)_$$commit; \
	prev=$$(ls -d $(PARITY_RUNS)/*/ 2>/dev/null | grep -v "/$$run/" | sort | tail -1); \
	PARITY_LABEL="$$(date '+%Y-%m-%d %H:%M'), commit $$commit" PARITY_PREV="$$prev" PARITY_KEEP=$(PARITY_KEEP) \
	PARITY_LATEST=$(PARITY_OUT) \
	$(CARGO) run -q --release -p firecraft-io --example parity_report -- $(PARITY_RUNS)/$$run $(REF_DIR)/*.png; \
	echo "All runs: $$(cd $(PARITY_RUNS) && pwd)/index.html"

prune:
	$(call PRUNE,)

# Only FireCraft's packages, for every target that has been built; third-party crates stay
# compiled, so the next build takes about a minute instead of a full rebuild.
clean:
	$(CARGO) clean $(addprefix -p ,$(OWN_PACKAGES))
	@for t in $(WIN_TARGET) $(WASM_TARGET) aarch64-apple-darwin x86_64-apple-darwin; do \
		if [ -d target/$$t ]; then $(CARGO) clean --target $$t $(addprefix -p ,$(OWN_PACKAGES)); fi; \
	done
	@echo "Kept compiled dependencies; 'make distclean' removes everything."

distclean:
	$(CARGO) clean
	@if [ -d $(DIST) ]; then rm -r $(DIST); fi

size:
	@du -sh target $(DIST) 2>/dev/null || true
	@du -sh target/*/ 2>/dev/null | sort -h || true
