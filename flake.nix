{
  description = "Legion Go desktop controls for Niri";
  inputs.nixpkgs.url = "github:NixOS/nixpkgs/nixos-26.05";

  outputs = { self, nixpkgs }:
    let
      system = "x86_64-linux";
      pkgs = nixpkgs.legacyPackages.${system};
      pname = "legion-desktop-input";
      pin = builtins.fromJSON (builtins.readFile ./release.json);
      binary = pkgs.stdenvNoCC.mkDerivation {
        inherit pname;
        inherit (pin) version;
        src = pkgs.fetchurl {
          url = "https://github.com/Soziapath/${pname}/releases/download/v${pin.version}/${pname}-${pin.version}-${system}.tar.gz";
          inherit (pin) hash;
        };
        sourceRoot = ".";
        installPhase = ''
          install -Dm755 ${pname} "$out/bin/${pname}"
        '';
        meta.mainProgram = pname;
      };
      mkSource = buildFeatures: pkgs.rustPlatform.buildRustPackage {
        inherit buildFeatures;
        inherit pname;
        version = (builtins.fromTOML (builtins.readFile ./Cargo.toml)).package.version;
        src = pkgs.lib.fileset.toSource {
          root = ./.;
          fileset = pkgs.lib.fileset.unions [ ./Cargo.lock ./Cargo.toml ./src ./default.json ];
        };
        cargoLock.lockFile = ./Cargo.lock;
        meta.mainProgram = pname;
      };
      source = mkSource [ ];
      inputplumber = mkSource [ "inputplumber" ];
      package = if builtins.pathExists ./release.json then binary else source;
      test = pkgs.runCommand "desktop-input-tests" { } ''
        export HOME="$TMPDIR/home"
        mkdir -p "$HOME"
        cd "$HOME"
        ${pkgs.bash}/bin/bash ${./tests/desktop-target.sh} ${./nix/desktop-target.sh}
        ${source}/bin/${pname} --check
        ${inputplumber}/bin/${pname} --check
        exe=${package}/bin/${pname}
        $exe --check
        $exe paths | grep -Fx "data=$HOME/.local/share/${pname}"
        export XDG_DATA_HOME="$TMPDIR/share"
        $exe paths | grep -Fx "data=$XDG_DATA_HOME/${pname}"
        export PROJECT_DATA_HOME="$TMPDIR/project files"
        $exe paths | grep -Fx "data=$PROJECT_DATA_HOME/${pname}"
        APP_DATA_DIR="$TMPDIR/test" $exe paths | grep -Fx "data=$TMPDIR/test"
        touch "$out"
      '';
      app = description: program: { type = "app"; inherit program; meta = { inherit description; }; };
      realize = name: target: app name (pkgs.lib.getExe (pkgs.writeShellApplication {
        inherit name;
        text = "echo ${target}";
      }));
      run = app "Run Legion Desktop Input" "${package}/bin/${pname}";
    in {
      packages.${system} = { default = package; inherit source inputplumber; };
      checks.${system}.default = test;
      apps.${system} = {
        inherit run;
        default = run;
        build = realize "build" package;
        test = realize "test" test;
      };
      devShells.${system}.default = pkgs.mkShell {
        packages = with pkgs; [ cargo rustc rustfmt clippy ];
      };
      nixosModules.default = import ./nix/module.nix { inherit self; };
      homeManagerModules.default = import ./nix/home.nix { inherit self; };
    };
}
