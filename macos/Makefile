.PHONY: build test dmg rust-dmg install images demos icon clean

build:   ## Build macos/dist/QuotaKite.app for this Mac
	scripts/build.sh

test:    ## Run the tests
	swift test

dmg:     ## Build the universal installer, macos/dist/QuotaKite.dmg
	scripts/build.sh dmg

rust-dmg:  ## Package the universal Rust preview
	scripts/build.sh dmg rust

install: build ## Build, then copy to /Applications (quit QuotaKite first)
	scripts/install.sh

images: icon  ## Regenerate static README images and social previews
	scripts/images.sh

demos: icon  ## Also render the animated README banners and MP4s (requires FFmpeg)
	scripts/images.sh --demos

icon:    ## Regenerate the macOS, Windows and README icons together
	swift scripts/icon.swift Resources/AppIcon.icns ../windows/Resources/QuotaKite.ico ../docs/images/icon.png

clean:   ## Remove build output
	rm -rf .build dist
