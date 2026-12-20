.DEFAULT_GOAL := help

APP_ID := com.divanv.Gainwire
PREFIX ?= $(HOME)/.local
BINDIR := $(PREFIX)/bin
APPSDIR := $(PREFIX)/share/applications
ICONDIR := $(PREFIX)/share/icons/hicolor

VERSION := $(shell awk -F\" '/^version = / { print $$2; exit }' Cargo.toml)
RELEASE_BRANCH := master
# GitHub, where the release workflow runs. A release pushes there as well as to origin (urd).
GITHUB_URL := git@github.com:divanvisagie/Gainwire.git
# The version `make release` cuts: V=x.y.z if given (it may be the current, never-tagged version),
# else the current one bumped by BUMP (patch, minor or major; patch by default).
BUMP ?= patch
NEXT_VERSION := $(or $(V),$(shell echo "$(VERSION)" | awk -F. -v b="$(BUMP)" '{ if (b == "major") print $$1+1 ".0.0"; else if (b == "minor") print $$1 "." $$2+1 ".0"; else if (b == "patch") print $$1 "." $$2 "." $$3+1 }'))
TAG := v$(NEXT_VERSION)
# Optional release notes (Markdown): make release NOTES=path/to/notes.md.
NOTES ?=
NOTES_FLAG := $(if $(NOTES),--notes-file "$(NOTES)")

# A throwaway config and data dir, so test runs never touch your settings or your rig.
SCRATCH_ENV := XDG_CONFIG_HOME=$(CURDIR)/target/scratch-config XDG_DATA_HOME=$(CURDIR)/target/scratch-data

.PHONY: help run dev build test test-audio check icons icon install stage uninstall appimage screenshot release release-check clean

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

icons: ## Render assets/gainwire-128.png and -256.png from packaging/linux/gainwire.svg
	cargo run -q --example render_icon -- 128 assets/gainwire-128.png
	cargo run -q --example render_icon -- 256 assets/gainwire-256.png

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
	install -Dm644 assets/gainwire-256.png $(DESTDIR)$(ICONDIR)/256x256/apps/$(APP_ID).png
	install -d $(DESTDIR)$(APPSDIR)
	sed 's|^Exec=gainwire|Exec=$(BINDIR)/gainwire|' packaging/linux/$(APP_ID).desktop > $(DESTDIR)$(APPSDIR)/$(APP_ID).desktop

uninstall: ## Remove what make install put in place
	rm -f $(BINDIR)/gainwire $(APPSDIR)/$(APP_ID).desktop
	rm -f $(ICONDIR)/scalable/apps/$(APP_ID).svg $(ICONDIR)/128x128/apps/$(APP_ID).png $(ICONDIR)/256x256/apps/$(APP_ID).png
	-update-desktop-database -q $(APPSDIR)
	-@test ! -f $(ICONDIR)/icon-theme.cache || gtk-update-icon-cache -q -t -f $(ICONDIR)

appimage: ## Build target/appimage/Gainwire-<version>-<arch>.AppImage
	scripts/appimage.sh

screenshot: build ## Regenerate docs/screenshot.png in Dark Orange, in a scratch config
	@rm -rf target/scratch-config target/scratch-data
	@mkdir -p docs target/scratch-config target/scratch-data
	$(SCRATCH_ENV) GAINWIRE_SCREENSHOT=docs/screenshot.png GAINWIRE_DEMO_NOTE=117.2 GAINWIRE_SKIN="Dark Orange" target/release/gainwire

# A release is driven from here and finished by .github/workflows/release.yml, as UnAmp's is.
# This target bumps the version, tags and pushes, opens a draft GitHub release and publishes the
# crate; the workflow then builds the AppImage on GitHub, attaches it, publishes the release and
# points the website's download link at it.
#
#   make release                 # next patch version
#   make release BUMP=minor      # or major
#   make release V=0.1.0         # a given version (the current one if untagged)
#   make release NOTES=notes.md  # written notes above the generated changelog
#
# The crate is checked with a dry run before anything is pushed, and published last: crates.io
# can't be undone, and if the upload fails the tag and draft are already out, so rerun just
# `cargo publish`.
release: ## Bump, tag and push a release, publish the crate; CI builds the AppImage (BUMP=minor|major, V=x.y.z, NOTES=file.md)
	git pull --ff-only --quiet origin "$(RELEASE_BRANCH)"
	@$(MAKE) --no-print-directory release-check
	@if [ "$(NEXT_VERSION)" != "$(VERSION)" ]; then \
		sed -i '0,/^version = ".*"/s//version = "$(NEXT_VERSION)"/' Cargo.toml && \
		cargo update --workspace --quiet && \
		git commit --quiet -m "Release $(TAG)" Cargo.toml Cargo.lock && \
		echo "Bumped $(VERSION) -> $(NEXT_VERSION)"; \
	fi
	cargo publish --dry-run --quiet
	git tag -a "$(TAG)" -m "$(TAG)"
	git push --quiet origin "$(RELEASE_BRANCH)" "$(TAG)"
	git push --quiet "$(GITHUB_URL)" "$(RELEASE_BRANCH)" "$(TAG)"
	gh release create "$(TAG)" --draft --title "$(TAG)" $(NOTES_FLAG) --generate-notes --verify-tag
	cargo publish
	@# publish's verify build shares target/debug and leaves the dev build's fingerprint pointing
	@# at target/package's sources, so `cargo run` stops seeing edits until this crate is cleaned.
	cargo clean -p gainwire
	@echo "Released gainwire $(NEXT_VERSION) to crates.io and pushed $(TAG)."
	@echo "GitHub is building the AppImage; the release goes public, and the site's download moves"
	@echo "to $(TAG), when it's done. Follow it with: gh run watch"

release-check: ## Verify a release can be cut (on master, clean, pushed, version valid and not yet tagged)
	@echo "$(NEXT_VERSION)" | grep -Eq '^[0-9]+\.[0-9]+\.[0-9]+$$' || { echo "can't release '$(NEXT_VERSION)': use V=x.y.z or BUMP=patch|minor|major"; exit 1; }
	@test -z "$(NOTES)" || test -f "$(NOTES)" || { echo "NOTES file not found: $(NOTES)"; exit 1; }
	@command -v gh >/dev/null 2>&1 || { echo "gh CLI is required: https://cli.github.com"; exit 1; }
	@branch="$$(git rev-parse --abbrev-ref HEAD)"; \
		test "$$branch" = "$(RELEASE_BRANCH)" || { echo "releases are cut from $(RELEASE_BRANCH), but you are on $$branch"; exit 1; }
	@test -z "$$(git status --porcelain)" || { echo "working tree has uncommitted changes"; exit 1; }
	@git fetch --quiet --tags origin "$(RELEASE_BRANCH)"
	@test "$$(git rev-parse HEAD)" = "$$(git rev-parse "origin/$(RELEASE_BRANCH)")" || { echo "HEAD differs from origin/$(RELEASE_BRANCH): push or pull first"; exit 1; }
	@! git rev-parse -q --verify "refs/tags/$(TAG)" >/dev/null || { echo "$(TAG) is already tagged: release the next version (the default) or pick another with V=x.y.z"; exit 1; }
	@echo "Ready to release $(TAG) from $(RELEASE_BRANCH) at $$(git rev-parse --short HEAD)"

clean: ## Remove build output
	cargo clean
