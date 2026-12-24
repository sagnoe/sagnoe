{ modulesPath, ... }:
{
  imports = [
    (modulesPath + "/profiles/minimal.nix")
    (modulesPath + "/profiles/qemu-guest.nix")
    ./disk.nix
  ];

  networking.hostName = "halt9000";
  security.acme.acceptTerms = true;
  networking.useDHCP = true;
  system.stateVersion = "26.11";

  users.users.root.openssh.authorizedKeys.keys =
    let key = builtins.getEnv "HALT9000_OPERATOR_KEY";
    in if key == "" then throw "Set HALT9000_OPERATOR_KEY" else [ key ];
  systemd.services.halt9000.serviceConfig.EnvironmentFile = "-/var/lib/halt9000-keys/dashboard.env";
  services.openssh = {
    enable = true;
    authorizedKeysInHomedir = true;
    settings = {
      PermitRootLogin = "prohibit-password";
      PasswordAuthentication = false;
      KbdInteractiveAuthentication = false;
    };
  };

  nix.settings = {
    experimental-features = [ "nix-command" "flakes" ];
    max-jobs = 1;
    cores = 1;
  };
  nix.gc = {
    automatic = true;
    dates = "weekly";
    options = "--delete-older-than 14d";
  };
  swapDevices = [{ device = "/swapfile"; size = 4096; }];
}
