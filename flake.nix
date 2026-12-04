{
  description = "Documentation websites for polyglot software projects";

  inputs = {
    nixpkgs.url = "github:NixOS/nixpkgs/nixos-unstable";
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
      systems = [
        "aarch64-darwin"
        "aarch64-linux"
        "x86_64-linux"
      ];
      forAllSystems = nixpkgs.lib.genAttrs systems;
      packageFor =
        system:
        let
          pkgs = import nixpkgs {
            inherit system;
            overlays = [ rust-overlay.overlays.default ];
          };
          manifest = builtins.fromTOML (builtins.readFile ./Cargo.toml);
          toolchain = pkgs.rust-bin.fromRustupToolchainFile ./rust-toolchain.toml;
          rustPlatform = pkgs.makeRustPlatform {
            cargo = toolchain;
            rustc = toolchain;
          };
        in
        rustPlatform.buildRustPackage {
          pname = manifest.package.name;
          inherit (manifest.package) version;

          src = pkgs.lib.fileset.toSource {
            root = ./.;
            fileset = pkgs.lib.fileset.unions [
              ./Cargo.lock
              ./Cargo.toml
              ./build.rs
              ./src
            ];
          };
          cargoLock.lockFile = ./Cargo.lock;

          nativeBuildInputs = [
            pkgs.pkg-config
            pkgs.installShellFiles
          ];
          buildInputs = [ pkgs.sqlite ];
          # Use nixpkgs SQLite even though Cargo enables the bundled feature.
          env.LIBSQLITE3_SYS_USE_PKG_CONFIG = "1";

          postInstall = ''
            installManPage target/man/*.1
            installShellCompletion --cmd diplodocus \
              --bash target/completions/diplodocus.bash \
              --fish target/completions/diplodocus.fish \
              --zsh target/completions/_diplodocus
          '';

          # Execution tests need the prepared language environments supplied by devenv.
          doCheck = false;
          doInstallCheck = true;
          installCheckPhase = ''
            runHook preInstallCheck
            "$out/bin/diplodocus" --version
            "$out/bin/diplodocus" --help > /dev/null
            for page in diplodocus diplodocus-bundle-export; do
              manpage="$out/share/man/man1/$page.1"
              test -s "$manpage" || test -s "$manpage.gz"
            done
            test -s "$out/share/bash-completion/completions/diplodocus.bash"
            test -s "$out/share/fish/vendor_completions.d/diplodocus.fish"
            test -s "$out/share/zsh/site-functions/_diplodocus"
            runHook postInstallCheck
          '';

          meta = {
            inherit (manifest.package) description;
            homepage = manifest.package.homepage;
            license = with pkgs.lib.licenses; [
              asl20
              mit
            ];
            mainProgram = "diplodocus";
            platforms = systems;
          };
        };
    in
    {
      packages = forAllSystems (
        system:
        let
          diplodocus = packageFor system;
        in
        {
          inherit diplodocus;
          default = diplodocus;
        }
      );

      apps = forAllSystems (
        system:
        let
          app = {
            type = "app";
            program = "${self.packages.${system}.diplodocus}/bin/diplodocus";
            meta.description = "Run Diplodocus";
          };
        in
        {
          diplodocus = app;
          default = app;
        }
      );

      checks = forAllSystems (system: {
        default = self.packages.${system}.diplodocus;
      });

      formatter = forAllSystems (system: nixpkgs.legacyPackages.${system}.nixfmt);
    };
}
