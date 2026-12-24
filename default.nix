# Comin uses nix-instantiate so the host environment is visible during evaluation.
# The flake still supplies the system definition and all locked inputs.
let
  # Keep ignored files, including the operator's OpenTofu state, outside the store.
  flake = builtins.getFlake "git+file://${toString ./.}";
  inherit (flake.nixosConfigurations.halt9000) config;
in {
  halt9000 = {
    inherit config;
    toplevel = config.system.build.toplevel;
  };
}
