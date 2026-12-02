{
  description = "calp: the calendar plan tool (declaration, snapshot extract, drift for the calendar-owned Stalwart objects). Consumed by the deployer (nixcal).";

  inputs.nixpkgs.url = "github:NixOS/nixpkgs/nixos-unstable";

  outputs =
    { self, nixpkgs }:
    let
      lib = nixpkgs.lib;
      systems = [ "x86_64-linux" "aarch64-linux" ];
      forAll = f: lib.genAttrs systems (s: f s nixpkgs.legacyPackages.${s});
      src = lib.fileset.toSource {
        root = ./.;
        fileset = lib.fileset.unions [ ./Cargo.toml ./Cargo.lock ./src ./examples ];
      };
      package = pkgs:
        pkgs.rustPlatform.buildRustPackage {
          pname = "calp";
          version = (lib.importTOML ./Cargo.toml).package.version;
          inherit src;
          cargoLock = {
            lockFile = ./Cargo.lock;
            # cmlp is a git dependency; this hash is of its fetched source.
            outputHashes."cmlp-0.1.0" = "sha256-OJ3RmmN6xsyJFrW24bokAEUJfawGkVkGu1f3bLTsLw8=";
          };
          doCheck = true;
          meta = {
            description = "Calendar plan tool for Stalwart";
            license = lib.licenses.lgpl3Plus;
            mainProgram = "calp";
          };
        };
    in
    {
      packages = forAll (_: pkgs: { default = package pkgs; calp = package pkgs; });
      checks = forAll (_: pkgs: { calp = package pkgs; });
    };
}
