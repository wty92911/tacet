# Tacet — build, test, verify and package the macOS Claude Network Guard.

CARGO        ?= cargo
SWIFT        ?= swift
CANTUS       ?= $(shell which cantus 2>/dev/null || echo /Users/terrytywang/Projects/cantus/target/debug/cantus)
APP_NAME     := Tacet.app
DIST         := dist
APP          := $(DIST)/$(APP_NAME)
INSTALL_APP  := /Applications/$(APP_NAME)
CLI_BIN_DIR  := $(HOME)/.local/bin
TARGET_DIR   ?= $(if $(CARGO_TARGET_DIR),$(CARGO_TARGET_DIR),$(CURDIR)/target)
RUST_BIN     := $(TARGET_DIR)/release/tacet
MACOS_MIN    := 14.0
SIGN_ID      ?= -

export MACOSX_DEPLOYMENT_TARGET := $(MACOS_MIN)

.PHONY: all fmt fmt-check lint test cantus-check build-cli install-cli build-macos verify-macos install-macos uninstall-macos clean

all: lint test cantus-check build-macos

fmt:
	$(CARGO) fmt --all

fmt-check:
	$(CARGO) fmt --all -- --check

lint: fmt-check
	$(CARGO) clippy --workspace --all-targets -- -D warnings

test:
	$(CARGO) test --workspace

cantus-check:
	$(CANTUS) check --strict

build-cli:
	$(CARGO) build --release -p tacet-cli

build-macos: build-cli
	$(SWIFT) build -c release --package-path macos
	rm -rf "$(APP)"
	mkdir -p "$(APP)/Contents/MacOS" "$(APP)/Contents/Resources"
	cp "$$($(SWIFT) build -c release --package-path macos --show-bin-path)/TacetApp" "$(APP)/Contents/MacOS/TacetApp"
	cp "$(RUST_BIN)" "$(APP)/Contents/MacOS/tacet"
	cp macos/Resources/Info.plist "$(APP)/Contents/Info.plist"
	cp macos/Resources/AppIcon.icns "$(APP)/Contents/Resources/AppIcon.icns"
	printf 'APPL????' > "$(APP)/Contents/PkgInfo"
	plutil -lint "$(APP)/Contents/Info.plist"
	codesign --force --deep --sign "$(SIGN_ID)" --timestamp=none "$(APP)"
	$(MAKE) verify-macos

verify-macos:
	codesign --verify --deep --strict --verbose=2 "$(APP)"
	@test "$$(/usr/libexec/PlistBuddy -c 'Print :CFBundleIdentifier' "$(APP)/Contents/Info.plist")" = "io.github.wty92911.Tacet"
	@file "$(APP)/Contents/MacOS/TacetApp"
	@file "$(APP)/Contents/MacOS/tacet"
	@echo "OK: $(APP) is a valid signed macOS menu bar bundle"

install-cli: build-cli
	mkdir -p "$(CLI_BIN_DIR)"
	cp "$(RUST_BIN)" "$(CLI_BIN_DIR)/tacet"
	@echo "Installed CLI: $(CLI_BIN_DIR)/tacet"

install-macos: build-macos install-cli
	-pkill -x TacetApp
	rm -rf "$(INSTALL_APP)"
	cp -R "$(APP)" "$(INSTALL_APP)"
	@echo "Installed $(INSTALL_APP) and $(CLI_BIN_DIR)/tacet."
	@echo "Next: open $(INSTALL_APP) && tacet setup"

uninstall-macos:
	-pkill -x TacetApp
	-"$(RUST_BIN)" uninstall || true
	rm -rf "$(INSTALL_APP)"
	@echo "Removed $(INSTALL_APP)."

clean:
	$(CARGO) clean
	rm -rf $(DIST) macos/.build
