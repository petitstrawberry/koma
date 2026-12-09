{
  description = "koma: a slide compiler";

  inputs.nixpkgs.url = "github:NixOS/nixpkgs/nixpkgs-unstable";

  outputs = { self, nixpkgs }:
    let
      systems = [ "x86_64-linux" "aarch64-linux" "x86_64-darwin" "aarch64-darwin" ];
      forAll = f: nixpkgs.lib.genAttrs systems (system: f nixpkgs.legacyPackages.${system});
      manifest = (nixpkgs.lib.importTOML ./Cargo.toml).package;
    in
    {
      packages = forAll (pkgs:
        let
          koma = pkgs.rustPlatform.buildRustPackage {
            pname = manifest.name;
            version = manifest.version;
            src = pkgs.lib.cleanSource ./.;
            cargoLock.lockFile = ./Cargo.lock;
            nativeBuildInputs = [ pkgs.makeWrapper ];
            # PNG output shells out to rsvg-convert.
            postInstall = ''
              wrapProgram $out/bin/koma --prefix PATH : ${pkgs.lib.makeBinPath [ pkgs.librsvg ]}
            '';
            meta = {
              mainProgram = "koma";
              license = with pkgs.lib.licenses; [ mit asl20 ];
            };
          };
        in
        { default = koma; koma = koma; });

      apps = forAll (pkgs: {
        default = {
          type = "app";
          program = "${self.packages.${pkgs.stdenv.hostPlatform.system}.default}/bin/koma";
        };
      });

      devShells = forAll (pkgs: {
        default = pkgs.mkShell {
          inputsFrom = [ self.packages.${pkgs.stdenv.hostPlatform.system}.default ];
          # lld links and wasm-tools wraps the example plugins (examples/plugins/build.sh).
          packages = with pkgs; [ rustfmt clippy rust-analyzer librsvg poppler-utils wasm-tools lld ];
        };
      });
    };
}
