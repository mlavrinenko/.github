{
  description = "Rust release maintenance tools";
  inputs.nixpkgs.url = "https://flakehub.com/f/DeterminateSystems/nixpkgs-26.11-chilled/0.1.tar.gz";

  outputs =
    { nixpkgs, ... }:
    let
      systems = [
        "x86_64-linux"
        "aarch64-linux"
        "aarch64-darwin"
      ];
      manifest = (builtins.fromTOML (builtins.readFile ./tools/gh-rust-maintainer/Cargo.toml)).package;
    in
    {
      packages = nixpkgs.lib.genAttrs systems (
        system:
        let
          pkgs = nixpkgs.legacyPackages.${system};
          maintainer = pkgs.rustPlatform.buildRustPackage {
            pname = manifest.name;
            inherit (manifest) version;
            src = pkgs.lib.fileset.toSource {
              root = ./.;
              fileset = pkgs.lib.fileset.unions [
                ./Cargo.toml
                ./Cargo.lock
                ./tools/gh-rust-maintainer/Cargo.toml
                ./tools/gh-rust-maintainer/README.md
                ./tools/gh-rust-maintainer/src
              ];
            };
            cargoLock.lockFile = ./Cargo.lock;
            nativeBuildInputs = [ pkgs.makeWrapper ];
            postInstall = ''
              wrapProgram "$out/bin/gh-rust-maintainer" --prefix PATH : ${
                pkgs.lib.makeBinPath [
                  pkgs.gh
                  pkgs.curl
                ]
              }
            '';
            meta.mainProgram = manifest.name;
          };
        in
        {
          default = maintainer;
          gh-rust-maintainer = maintainer;
        }
      );
    };
}
