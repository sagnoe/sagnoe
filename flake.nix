{
  description = "HALT9000 browser report collector";
  inputs.nixpkgs.url = "github:NixOS/nixpkgs/nixos-unstable";
  inputs.disko = { url = "github:nix-community/disko"; inputs.nixpkgs.follows = "nixpkgs"; };
  inputs.comin = { url = "github:nlewo/comin"; inputs.nixpkgs.follows = "nixpkgs"; };

  outputs = { self, nixpkgs, comin, disko }:
    let
      each = nixpkgs.lib.genAttrs [ "aarch64-darwin" "aarch64-linux" "x86_64-linux" ];
      domain = builtins.getEnv "HALT9000_DOMAIN";
      gitUrl = builtins.getEnv "HALT9000_GIT_URL";
    in {
      packages = each (system:
        let
          pkgs = nixpkgs.legacyPackages.${system};
          wheel = (builtins.fromJSON (builtins.readFile ./nix/duckpack.json)).${system};
          duckdb = import ./nix/duckdb.nix { inherit pkgs system; };
        in nixpkgs.lib.optionalAttrs (system == "x86_64-linux") {
          browser-vm = (nixpkgs.lib.nixosSystem {
            inherit system;
            specialArgs = { inherit self; };
            modules = [ ./runtime/hetzner/browser-vm.nix ];
          }).config.system.build.vm;
        } // {
          inherit duckdb;
          duckpack = pkgs.python3Packages.buildPythonApplication {
            pname = "duckpack";
            version = "0.3.7";
            format = "wheel";
            src = pkgs.fetchurl wheel;
            nativeBuildInputs = pkgs.lib.optional pkgs.stdenv.hostPlatform.isLinux pkgs.autoPatchelfHook;
            buildInputs = [ pkgs.stdenv.cc.cc.lib ];
            pythonImportsCheck = [ "duckpack" ];
          };
          default = pkgs.rustPlatform.buildRustPackage {
            pname = "halt9000";
            version = "0.1.0";
            src = pkgs.lib.fileset.toSource {
              root = ./.;
              fileset = pkgs.lib.fileset.unions [ ./Cargo.lock ./Cargo.toml ./src ./tests ./tables ./dashboard/dist ./dashboard/index.html ./dashboard/home.html ./docs ];
            };
            cargoLock.lockFile = ./Cargo.lock;
            nativeBuildInputs = [ pkgs.cmake pkgs.perl ];
            buildInputs = [ duckdb.lib ];
            env.DUCKDB_LIB_DIR = "${duckdb.lib}/lib";
            env.DUCKDB_INCLUDE_DIR = "${duckdb.lib}/include";
            # Use the AWS-LC sources pinned by Cargo.lock.
            preBuild = "unset AWS_LC_SYS_USE_SYSTEM";
          };
        });
      devShells = each (system:
        let pkgs = nixpkgs.legacyPackages.${system}; in {
          # The Kubernetes test uses the operator's local Docker engine.
          kubernetes = pkgs.mkShellNoCC {
            packages = with pkgs; [ just kind kubectl openssl curl ];
          };
          default = pkgs.mkShell {
            DUCKDB_LIB_DIR = "${self.packages.${system}.duckdb.lib}/lib";
            DUCKDB_INCLUDE_DIR = "${self.packages.${system}.duckdb.lib}/include";
            shellHook = ''
              if git rev-parse --is-inside-work-tree >/dev/null 2>&1; then
                if ! git config --get core.hooksPath >/dev/null; then
                  git config --local core.hooksPath .githooks
                fi
              fi
            '' + pkgs.lib.optionalString pkgs.stdenv.hostPlatform.isDarwin ''
              # The macOS DuckDB library uses @rpath/libduckdb.dylib.
              export NIX_LDFLAGS="$NIX_LDFLAGS -rpath $DUCKDB_LIB_DIR"
            '';
            packages = (with pkgs; [
              git just cargo rustc clippy rustfmt rust-analyzer cargo-mutants cmake perl
              nssTools geckodriver chromedriver k6 opentofu nixos-anywhere
              nginx apacheHttpd traefik caddy frankenphp
            ]) ++ pkgs.lib.optionals pkgs.stdenv.hostPlatform.isLinux [ pkgs.firefox pkgs.chromium ]
              ++ (with self.packages.${system}; [ duckdb duckdb.lib duckpack ]);
          };
        });
      # Only expose deployable hosts when the installer or Comin provides the settings.
      nixosConfigurations = nixpkgs.lib.optionalAttrs (domain != "" && gitUrl != "") {
        halt9000 = nixpkgs.lib.nixosSystem {
          system = "x86_64-linux";
          modules = [
            disko.nixosModules.disko
            self.nixosModules.deployment
            ./runtime/hetzner/server.nix
            { services.halt9000 = { enable = true; inherit domain; }; }
          ];
        };
        # Let Comin build the collector after the first boot, when swap is available.
        halt9000-bootstrap = self.nixosConfigurations.halt9000.extendModules {
          modules = [ ({ lib, ... }: { services.halt9000.enable = lib.mkForce false; }) ];
        };
      };
      nixosModules.default = import ./nix/service.nix self;
      nixosModules.deployment = {
        imports = [ self.nixosModules.default comin.nixosModules.default ];
        nixpkgs.overlays = [ comin.overlays.default ];
        systemd.services.comin.serviceConfig.EnvironmentFile = "/var/lib/halt9000-keys/host.env";
        services.comin = {
          enable = true;
          repositoryType = "nix";
          systemAttr = "halt9000";
          # The initial Rust build runs on one core.
          buildTimeout = 7200;
          remotes = [{
            name = "origin";
            url = gitUrl;
            auth = nixpkgs.lib.optionalAttrs (builtins.match "git@.*" gitUrl != null) {
              ssh_known_hosts_path = "/var/lib/halt9000-keys/known_hosts";
              username = "git";
              ssh_deploy_key_path = "/var/lib/halt9000-keys/github";
            };
            branches.main.name = "main";
          }];
        };
      };
    };
}
