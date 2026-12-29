self: { config, pkgs, lib, ... }:
let
  cfg = config.services.halt9000;
  database = "/var/lib/halt9000/collector.duckdb";
  packages = self.packages.${pkgs.stdenv.hostPlatform.system};
  schema = lib.fileset.toSource {
    root = ../.;
    fileset = lib.fileset.unions [ ../duckpack.toml ../tables ];
  };
in {
  options.services.halt9000 = {
    enable = lib.mkEnableOption "HALT9000";
    domain = lib.mkOption { type = lib.types.str; };
  };
  config = lib.mkIf cfg.enable {
    environment.systemPackages = [ packages.duckdb ];
    security.acme.certs.${cfg.domain} = {
      listenHTTP = ":80";
      reloadServices = [ "halt9000.service" ];
    };
    networking.firewall.allowedTCPPorts = [ 80 443 ];
    systemd.sockets.halt9000 = {
      wantedBy = [ "sockets.target" ];
      listenStreams = [ "443" ];
    };
    systemd.services.halt9000 = {
      requires = [ "halt9000.socket" ];
      after = [ "halt9000.socket" "acme-${cfg.domain}.service" ];
      wants = [ "acme-${cfg.domain}.service" ];
      path = [ packages.duckdb packages.duckpack ];
      environment.DB = database;
      serviceConfig = {
        DynamicUser = true;
        StateDirectory = "halt9000";
        WorkingDirectory = "/var/lib/halt9000";
        LoadCredential = [
          "cert:/var/lib/acme/${cfg.domain}/fullchain.pem"
          "key:/var/lib/acme/${cfg.domain}/key.pem"
        ];
        Environment = [ "CERT=%d/cert" "KEY=%d/key" ];
        ExecStartPre = "${pkgs.runtimeShell} ${../runtime/apply-schema.sh} ${schema}";
        ExecStart = "${packages.default}/bin/halt9000";
        IPAddressDeny = "any";
        NoNewPrivileges = true;
        PrivateTmp = true;
        ProtectHome = true;
        ProtectSystem = "strict";
        PrivateDevices = true;
        Restart = "on-failure";
        RestartSec = 5;
      };
    };
  };
}
