{
  description = "GitHub repository and release maintenance";
  inputs.nixpkgs.url = "https://flakehub.com/f/DeterminateSystems/nixpkgs-26.11-chilled/0.1.tar.gz";

  outputs =
    { self, nixpkgs }:
    let
      systems = [
        "x86_64-linux"
        "aarch64-linux"
        "aarch64-darwin"
      ];
      tool = ./tools/gh-maintainer;
      manifest = (builtins.fromTOML (builtins.readFile (tool + "/Cargo.toml"))).package;
    in
    {
      homeManagerModules.default =
        { pkgs, lib, ... }:
        let
          maintainer = self.packages.${pkgs.stdenv.hostPlatform.system}.gh-maintainer;
        in
        {
          home.packages = [ maintainer ];
          xdg.dataFile."gh/extensions/gh-mt/gh-mt".source = lib.getExe maintainer;
        };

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
                (tool + "/Cargo.toml")
                (tool + "/README.md")
                (tool + "/src")
              ];
            };
            cargoLock.lockFile = ./Cargo.lock;
            nativeBuildInputs = [ pkgs.makeWrapper ];
            postInstall = ''
              wrapProgram "$out/bin/${manifest.name}" --prefix PATH : ${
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
          ${manifest.name} = maintainer;
        }
      );
    };
}
