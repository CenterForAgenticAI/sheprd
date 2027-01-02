{
  description = "Sheprd: a native GPUI client for an existing local Herdr daemon";

  inputs = {
    nixpkgs.url = "github:NixOS/nixpkgs/nixos-unstable";
    # Build with exactly the toolchain rust-toolchain.toml pins, not whatever
    # rustc the nixpkgs revision happens to carry.
    rust-overlay = {
      url = "github:oxalica/rust-overlay";
      inputs.nixpkgs.follows = "nixpkgs";
    };
  };

  outputs =
    {
      self,
      nixpkgs,
      rust-overlay,
    }:
    let
      inherit (nixpkgs) lib;
      systems = [
        "x86_64-linux"
        "aarch64-linux"
        "aarch64-darwin"
      ];
      forAllSystems =
        f:
        lib.genAttrs systems (
          system:
          f (
            import nixpkgs {
              inherit system;
              overlays = [ rust-overlay.overlays.default ];
            }
          )
        );
      herdrCoreData = builtins.fromJSON (builtins.readFile ./scripts/release/herdr-core.json);
      package =
        pkgs:
        let
          inherit (pkgs.stdenv.hostPlatform) isDarwin isLinux;
          toolchain = pkgs.rust-bin.fromRustupToolchainFile ./rust-toolchain.toml;
          rustPlatform = pkgs.makeRustPlatform {
            cargo = toolchain;
            rustc = toolchain;
          };
          # Loaded with dlopen at runtime on Linux, so the linker never records them.
          runtimeLibraries = lib.optionals isLinux [
            pkgs.vulkan-loader
            pkgs.wayland
          ];
          # The pinned Linux binaries are self-contained and run directly on NixOS.
          herdrCoreTarget = "${if isDarwin then "macos" else "linux"}-${pkgs.stdenv.hostPlatform.parsed.cpu.name}";
          herdrCore =
            let
              entry = herdrCoreData.targets.${herdrCoreTarget};
              tarball = pkgs.fetchurl {
                inherit (entry) url sha256;
              };
            in
            # The notices drop the page breaks fetch-herdr-core.py drops too.
            pkgs.runCommand "herdr-core" { } ''
              mkdir -p $out/bin $out/share notices
              tar -xzf ${tarball} -C $out/bin herdr-core
              chmod 755 $out/bin/herdr-core
              tar -xzf ${tarball} -C notices THIRD-PARTY-NOTICES
              {
                printf 'herdr-core %s (THIRD-PARTY-NOTICES from its release archive)\n\n' '${herdrCoreData.version}'
                sed -E '/^\[[0-9]+ more lines in file\. Use offset=[0-9]+ to continue\.\]$/d' notices/THIRD-PARTY-NOTICES
              } > $out/share/herdr-core-licenses.txt
            '';
          nearby = pkgs.callPackage ./macos/sheprd-nearby/package.nix { };
          # The Moonframe checkout Cargo.lock pins; its hash is the one Cargo's
          # vendoring checks too.
          moonframePackage = lib.findFirst (crate: crate.name == "moonframe") null (
            lib.importTOML ./Cargo.lock
          ).package;
          moonframeRev = lib.last (lib.splitString "#" moonframePackage.source);
          moonframeHashRev = "0607acfd394a8d6a8408741654961e01d8e26dfa";
          moonframeHash =
            assert lib.assertMsg (moonframeRev == moonframeHashRev)
              "flake.nix moonframeHash is for ${moonframeHashRev}, but Cargo.lock pins ${moonframeRev}";
            "sha256-WYo9RdFlySZbgTgz7xSS8XZOq1pWZw8nVyeEwz52hvM=";
          # Cargo.toml names Moonkit's branch, as Moonframe does, so that both
          # share one copy. Name the commit here, so that `cargo update` alone
          # cannot move it: change both with the revision.
          moonkitPackage = lib.findFirst (crate: crate.name == "moonkit-luau") null (
            lib.importTOML ./Cargo.lock
          ).package;
          moonkitRev = lib.last (lib.splitString "#" moonkitPackage.source);
          moonkitHashRev = "18d00dea5b4ede13ed58e3003fc2f20e075ef25c";
          moonkitHash =
            assert lib.assertMsg (moonkitRev == moonkitHashRev)
              "flake.nix moonkitHash is for ${moonkitHashRev}, but Cargo.lock pins ${moonkitRev}";
            "sha256-hmVzgCJ0nGWGyrybHF/IVrDLyBy8zfiqNiwULq3a69Y=";
          moonframeSrc = pkgs.fetchgit {
            url = "https://github.com/moonframehq/moonframe";
            rev = moonframeRev;
            hash = moonframeHash;
            fetchSubmodules = true;
          };
        in
        rustPlatform.buildRustPackage {
          pname = "sheprd";
          version = "0-unstable-${lib.substring 0 8 (self.lastModifiedDate or "19700101")}";
          src = lib.fileset.toSource {
            root = ./.;
            fileset = lib.fileset.unions [
              ./.cargo/test-built-cli.sh
              ./Cargo.toml
              ./Cargo.lock
              ./rust-toolchain.toml
              ./crates
              ./assets
              # The agent skill is compiled into the executable.
              ./skills
              ./LICENSE
              ./NOTICE
              ./scripts/release/org.sheprd.Sheprd.desktop
              ./scripts/release/org.sheprd.SheprdVM.desktop
              # The herdr-core release a remote install pins is compiled in.
              ./scripts/release/herdr-core.json
              # The Linux guest agent a virtual machine seed installs is compiled in.
              ./linux/sheprd-machine-agent/agent.py
              ./linux/sheprd-machine-agent/forward.py
              ./linux/sheprd-machine-agent/network.py
              ./linux/sheprd-machine-agent/stream.py
              ./linux/sheprd-machine-agent/wayland.py
              ./linux/sheprd-machine-agent/sandbox/init
              ./linux/sheprd-machine-agent/sandbox/stop
            ];
          };
          cargoLock = {
            lockFile = ./Cargo.lock;
            # All Moonframe crates (including moonframe-diagram) share this
            # pinned Git checkout, including when optional features are off.
            outputHashes."moonframe-${moonframePackage.version}" = moonframeHash;
            outputHashes."moonkit-luau-${moonkitPackage.version}" = moonkitHash;
            # The Lumen protocol and optional worker share a separate Moonkit revision.
            outputHashes."moonkit-harness-0.1.0" = "sha256-k8+7az0fe1pYZmjP+wg2K3yIXThUhUK7k7gnr4OFgKc=";
            # Sheprd's AccessKit fork, pinned in Cargo.toml's [patch.crates-io].
            outputHashes."accesskit_macos-0.26.3" = "sha256-aBhgu63Zq/jiEEW/Tu0iiQr3srZfTjLMnAgohTMqUUk=";
          };
          # Moonframe's crates compile in files from the root of its repository
          # (the Luau types, its app, assets, skills, toolchain file) by paths
          # that climb out of the crate. Vendored one crate per folder, those
          # paths land in the vendor folder's parent, so put the files there.
          preBuild = ''
            # gpui_platform_apple's build script reads GPUI's sources from a
            # sibling `gpui` folder, else asks `cargo metadata`, which cannot
            # run offline here. Vendored folders carry their version.
            vendorDir="''${cargoDepsCopy:-$NIX_BUILD_TOP/cargo-vendor-dir}"
            for gpui in "$vendorDir"/gpui-[0-9]*; do
              [ -e "$vendorDir/gpui" ] || ln -s "$(basename "$gpui")" "$vendorDir/gpui"
            done
            moonframeRoot="$(dirname "$vendorDir")"
            for entry in .claude app apps assets examples patterns rust-toolchain.toml types wit; do
              if [ -e "${moonframeSrc}/$entry" ]; then
                cp -R --no-preserve=mode "${moonframeSrc}/$entry" "$moonframeRoot/$entry"
              fi
            done
          '';
          # The app starts chats with the sheprd-acp beside its executable,
          # runs the sheprd-remote-control beside it as a user service, runs
          # automations in the sheprd-automate there, posts notifications
          # while it is closed through the sheprd-notify there, and starts
          # sheprd-nearby for nearby pairing and presence over Bluetooth.
          cargoBuildFlags = [
            "-p"
            "sheprd-gpui"
            "-p"
            "sheprd-acp"
            "-p"
            "sheprd-remote-control"
            "-p"
            "sheprd-automate"
            "-p"
            "sheprd-notify"
          ]
          ++ lib.optionals isLinux [
            "-p"
            "sheprd-nearby"
            "-p"
            "sheprd-machine-broker"
            "-p"
            "sheprd-vm-menubar"
          ];
          # Test the optimized executable without rebuilding it with dev features.
          checkPhase = ''
            runHook preCheck
            bash .cargo/test-built-cli.sh "$(rustc --print host-tuple)"
            runHook postCheck
          '';
          nativeBuildInputs = [
            pkgs.pkg-config
            rustPlatform.bindgenHook
          ]
          ++ lib.optionals isLinux [
            pkgs.makeWrapper
          ];
          buildInputs =
            lib.optionals isLinux [
              pkgs.alsa-lib
              pkgs.fontconfig
              pkgs.freetype
              pkgs.gtk3
              pkgs.libsoup_3
              pkgs.libxkbcommon
              pkgs.libxcb
              pkgs.sqlite
              pkgs.webkitgtk_4_1
            ]
            ++ runtimeLibraries
            ++ lib.optionals isDarwin [
              pkgs.apple-sdk_14
              pkgs.libiconv
            ];

          env =
            if isDarwin then
              {
                MACOSX_DEPLOYMENT_TARGET = "14.2";
              }
            else
              {
                # Host tools only. The Ubuntu guest uses its own paths.
                SHEPRD_SANDBOX_HOST_PYTHON = "${pkgs.python3}/bin/python3";
                SHEPRD_SANDBOX_HOST_GIT = "${pkgs.gitMinimal}/bin/git";
                # Nixpkgs splits getent out of glibc's bin output.
                SHEPRD_SANDBOX_HOST_GETENT = "${pkgs.glibc.getent}/bin/getent";
              };

          # No updater key is embedded, so this build never replaces itself;
          # Nix owns the store path and upgrades come from the flake.
          postInstall =
            if isDarwin then
              ''
                app="$out/Applications/Sheprd.app"
                mkdir -p "$app/Contents/MacOS" "$app/Contents/Resources"

                # Relocate compiled executables into the macOS app bundle
                for bin in sheprd sheprd-acp sheprd-remote-control sheprd-automate sheprd-notify; do
                  mv "$out/bin/$bin" "$app/Contents/MacOS/$bin"
                done
                install -Dm755 ${nearby}/bin/sheprd-nearby "$app/Contents/MacOS/sheprd-nearby"

                install -Dm755 ${herdrCore}/bin/herdr-core "$app/Contents/MacOS/herdr-core"

                # Legacy and helper symlinks in bundle
                ln -s sheprd "$app/Contents/MacOS/herdr-gpui"
                for helper in acp automate nearby remote-control; do
                  ln -s "sheprd-$helper" "$app/Contents/MacOS/herdr-$helper"
                done

                # Bundle metadata and resources
                cp assets/macos/Info.plist "$app/Contents/Info.plist"
                cp assets/icons/Sheprd.icns "$app/Contents/Resources/Sheprd.icns"
                cp assets/icons/Sheprd.car "$app/Contents/Resources/Assets.car"
                cp LICENSE NOTICE "$app/Contents/Resources/"
                cp crates/sheprd-gpui/SOUND-NOTICE.md "$app/Contents/Resources/"
                cp assets/icons/LICENSE-octicons "$app/Contents/Resources/"
                cp ${herdrCore}/share/herdr-core-licenses.txt "$app/Contents/Resources/HERDR-CORE-LICENSES.txt"

                # Expose binaries on PATH via symlinks pointing into the bundle
                mkdir -p $out/bin
                for executable in sheprd sheprd-acp sheprd-remote-control sheprd-automate sheprd-notify sheprd-nearby; do
                  ln -s "$app/Contents/MacOS/$executable" "$out/bin/$executable"
                done
                ln -s "$app/Contents/MacOS/sheprd" "$out/bin/herdr-gpui"
                for helper in acp automate nearby remote-control; do
                  ln -s "$app/Contents/MacOS/sheprd-$helper" "$out/bin/herdr-$helper"
                done
                ln -s "$app/Contents/MacOS/herdr-core" "$out/bin/herdr-core"
              ''
            else
              ''
                # Exercise the broker's exact paths and report the failing tool.
                "$SHEPRD_SANDBOX_HOST_PYTHON" -ISB -c "import gzip, subprocess, tempfile"
                "$SHEPRD_SANDBOX_HOST_GIT" --version
                "$SHEPRD_SANDBOX_HOST_GETENT" --version >/dev/null
                ln -s ${herdrCore}/bin/herdr-core "$out/bin/herdr-core"
                install -Dm644 ${herdrCore}/share/herdr-core-licenses.txt \
                  "$out/share/licenses/sheprd/HERDR-CORE-LICENSES.txt"
                install -Dm644 scripts/release/org.sheprd.Sheprd.desktop \
                  $out/share/applications/org.sheprd.Sheprd.desktop
                install -Dm644 scripts/release/org.sheprd.SheprdVM.desktop \
                  $out/share/applications/org.sheprd.SheprdVM.desktop
                install -Dm644 assets/icons/sheprd-linux.svg \
                  $out/share/icons/hicolor/scalable/apps/sheprd.svg
              '';

          postFixup = lib.optionalString isLinux ''
            patchelf --add-rpath ${lib.makeLibraryPath runtimeLibraries} $out/bin/sheprd $out/bin/sheprd-vm-menubar
            wrapProgram $out/bin/sheprd \
              --prefix PATH : ${
                lib.makeBinPath [
                  pkgs.wl-clipboard
                  pkgs.xclip
                ]
              }
            # Point at the final wrapper, including its clipboard PATH setup.
            ln -s sheprd $out/bin/herdr-gpui
            for helper in acp automate nearby remote-control; do
              ln -s "sheprd-$helper" "$out/bin/herdr-$helper"
            done
          '';
          meta = {
            description = "Native GPUI client for an existing local Herdr daemon";
            homepage = "https://sheprd.org";
            license = lib.licenses.asl20;
            mainProgram = "sheprd";
            platforms = systems;
          };
        };

      packagesFor =
        pkgs:
        let
          base = package pkgs;
          # Third-party crates use these local patches (and their transitive
          # path dependencies). They need real implementations in both builds.
          patches = [ "embed-resource" "sheprd-chat-protocol" "sheprd-machine-screen" ];
          stubs = builtins.filter (
            name: builtins.pathExists (./crates + "/${name}/Cargo.toml") && !(builtins.elem name patches)
          ) (builtins.attrNames (builtins.readDir ./crates));
          manifest = name: lib.importTOML (./crates + "/${name}/Cargo.toml");
          # Keep target discovery and feature resolution identical. Only the
          # existence of each entry point matters, never its contents.
          stubTargets =
            name:
            let
              crate = manifest name;
              targets = builtins.filter (file: builtins.pathExists (./crates + "/${name}/${file}")) [
                "src/lib.rs"
                "src/main.rs"
                "build.rs"
              ] ++ map (t: t.path or "tests/${t.name}.rs") (crate.test or [ ])
                ++ map (t: t.path or "examples/${t.name}.rs") (crate.example or [ ]);
            in
            lib.concatMapStringsSep "\n" (file: ''
              mkdir -p ${lib.escapeShellArg "crates/${name}/${dirOf file}"}
              echo 'fn main() {}' > ${lib.escapeShellArg "crates/${name}/${file}"}
            '') targets;
          cleanFlags = lib.concatMap (name: [ "-p" (manifest name).package.name ]) stubs;
          # Inherit the exact build flags, vendoring, native libraries and
          # toolchain. Keep the date and application sources out of the key.
          deps = base.overrideAttrs (old: {
            name = "sheprd-dependencies";
            pname = "sheprd-dependencies";
            version = "1";
            src = lib.fileset.toSource {
              root = ./.;
              fileset = lib.fileset.unions (
                [ ./Cargo.toml ./Cargo.lock ./rust-toolchain.toml ]
                ++ map (name: ./crates + "/${name}") patches
                ++ map (name: ./crates + "/${name}/Cargo.toml") stubs
              );
            };
            postPatch = (old.postPatch or "") + lib.concatMapStringsSep "\n" stubTargets stubs;
            doCheck = false;
            dontFixup = true;
            postFixup = "";
            postInstall = "";
            installPhase = ''
              cargo clean --offline --release --target "$(rustc --print host-tuple)" ${lib.escapeShellArgs cleanFlags}
              mkdir -p "$out"
              tar -cf - target | ${pkgs.zstd}/bin/zstd -1 -T0 -o "$out/target.tar.zst"
            '';
          });
          app = base.overrideAttrs (old: {
            preBuild = old.preBuild + ''
              ${pkgs.zstd}/bin/zstd -dc ${deps}/target.tar.zst | tar -xf -
            '';
          });
        in
        {
          default = app;
          sheprd = app;
          herdr-gpui = app;
          sheprd-deps = deps;
        };
    in
    {
      packages = forAllSystems packagesFor;
      overlays.default = final: _prev: {
        sheprd = self.packages.${final.stdenv.hostPlatform.system}.default;
        herdr-gpui = self.packages.${final.stdenv.hostPlatform.system}.default;
      };
    };
}
