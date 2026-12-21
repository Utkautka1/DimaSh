{
  description = "dimash — fast, safe, predictable Linux shell written from scratch in Rust";

  inputs = {
    nixpkgs.url = "github:NixOS/nixpkgs/nixos-unstable";
  };

  outputs = { self, nixpkgs }:
    let
      systems = [ "x86_64-linux" "aarch64-linux" ];
      forAllSystems = f: nixpkgs.lib.genAttrs systems (system: f nixpkgs.legacyPackages.${system});
    in {
      packages = forAllSystems (pkgs: {
        default = pkgs.rustPlatform.buildRustPackage {
          pname = "dimash";
          version = "0.1.0";
          src = ./.;
          cargoLock.lockFile = ./Cargo.lock;
          cargoBuildFlags = [ "-p" "dimash-cli" ];
          doCheck = false;
          meta = with pkgs.lib; {
            description = "Fast, safe, predictable Linux shell in Rust with zero external deps";
            homepage = "https://github.com/Utkautka1/DimaSh";
            license = [ licenses.mit licenses.asl20 ];
            platforms = platforms.linux;
            mainProgram = "dimash";
          };
        };
      });
    };
}
