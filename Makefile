.DEFAULT_GOAL := help

APP_ID := com.divanv.Gainwire
PREFIX ?= $(HOME)/.local
BINDIR := $(PREFIX)/bin
APPSDIR := $(PREFIX)/share/applications
ICONDIR := $(PREFIX)/share/icons/hicolor

# A throwaway config and data dir, so test runs never touch your settings or your rig.
SCRATCH_ENV := XDG_CONFIG_HOME=$(CURDIR)/target/scratch-config XDG_DATA_HOME=$(CURDIR)/target/scratch-data

.PHONY: help run dev build test test-audio check icons icon install stage uninstall appimage screenshot clean

help: ## Show this help
	@echo "Usage: make <target>"
	@echo
	@awk 'BEGIN { FS = ":.*## " } /^[a-z-]+:.*## / { printf "  \033[1m%-14s\033[0m %s\n", $$1, $$2 }' $(MAKEFILE_LIST)

run: ## Run in a scratch config
	@mkdir -p target/scratch-config target/scratch-data
	$(SCRATCH_ENV) cargo run

dev: ## Run with live reload (requires cargo-watch)
	@command -v cargo-watch >/dev/null 2>&1 || { echo "cargo-watch is required: cargo install cargo-watch"; exit 1; }
	@mkdir -p target/scratch-config target/scratch-data
	$(SCRATCH_ENV) cargo watch -x run

build: ## Build a release binary
	cargo build --release

test: ## Run the tests
	cargo test

test-audio: ## Open the real default devices for a second, the output at -60 dB
	cargo test -- --ignored --nocapture

check: test ## Run the tests and clippy
	cargo clippy --all-targets -- -D warnings

icons: ## Render assets/gainwire-128.png from packaging/linux/gainwire.svg
	cargo run -q --example render_icon -- 128 assets/gainwire-128.png

icon: ## docs/icon.png: the app icon at 120 px, for the README
	scripts/icon.sh

# For the current user; no sudo. The launcher's Exec gets the absolute path,
# so it works even if $(BINDIR) isn't on the session's PATH.
install: build ## Install Gainwire and its launcher for the current user (PREFIX=~/.local)
	$(MAKE) --no-print-directory stage
	-update-desktop-database -q $(APPSDIR)
	@# GTK trusts an icon cache over the folder, so refresh one if it's there.
	-@test ! -f $(ICONDIR)/icon-theme.cache || gtk-update-icon-cache -q -t -f $(ICONDIR)
	@echo "Installed $(BINDIR)/gainwire and the $(APP_ID) launcher"

# What install puts in place, under $(DESTDIR) if set. Built already.
stage:
	install -Dm755 target/release/gainwire $(DESTDIR)$(BINDIR)/gainwire
	install -Dm644 packaging/linux/gainwire.svg $(DESTDIR)$(ICONDIR)/scalable/apps/$(APP_ID).svg
	install -Dm644 assets/gainwire-128.png $(DESTDIR)$(ICONDIR)/128x128/apps/$(APP_ID).png
	install -d $(DESTDIR)$(APPSDIR)
	sed 's|^Exec=gainwire|Exec=$(BINDIR)/gainwire|' packaging/linux/$(APP_ID).desktop > $(DESTDIR)$(APPSDIR)/$(APP_ID).desktop

uninstall: ## Remove what make install put in place
	rm -f $(BINDIR)/gainwire $(APPSDIR)/$(APP_ID).desktop
	rm -f $(ICONDIR)/scalable/apps/$(APP_ID).svg $(ICONDIR)/128x128/apps/$(APP_ID).png
	-update-desktop-database -q $(APPSDIR)
	-@test ! -f $(ICONDIR)/icon-theme.cache || gtk-update-icon-cache -q -t -f $(ICONDIR)

appimage: ## Build target/appimage/Gainwire-<version>-<arch>.AppImage
	scripts/appimage.sh

screenshot: build ## Regenerate docs/screenshot-*.png in a scratch config
	@rm -rf target/scratch-config target/scratch-data
	@mkdir -p docs target/scratch-config target/scratch-data
	$(SCRATCH_ENV) GAINWIRE_SCREENSHOT=docs/screenshot.png GAINWIRE_DEMO_NOTE=110.6 target/release/gainwire
	$(SCRATCH_ENV) GAINWIRE_SCREENSHOT=docs/screenshot-dark-orange.png GAINWIRE_DEMO_NOTE=110.6 GAINWIRE_SKIN="Dark Orange" target/release/gainwire

clean: ## Remove build output
	cargo clean
