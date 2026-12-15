{
  description = "Clip: instant-replay game clipping for Linux";

  inputs.nixpkgs.url = "github:NixOS/nixpkgs/nixos-unstable";

  outputs = { self, nixpkgs }:
    let
      systems = [ "x86_64-linux" "aarch64-linux" ];
      forAll = f: nixpkgs.lib.genAttrs systems (system:
        let pkgs = import nixpkgs { inherit system; };
        in f system pkgs);
    in {
      packages = forAll (system: pkgs: {
        default = pkgs.callPackage ./nix/package.nix { };
        clip = self.packages.${system}.default;
      });

      apps = forAll (system: pkgs: {
        default = {
          type = "app";
          program = "${self.packages.${system}.default}/bin/clip";
        };
      });

      devShells = forAll (_: pkgs: {
        default = import ./shell.nix { inherit pkgs; };
      });
    };
}
