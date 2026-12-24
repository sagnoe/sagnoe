# Boot the same socket, service, DuckPack migration and Nix package as on Hetzner.
# The host supplies a loopback test origin and the public test certificate fixture.
{ self, lib, pkgs, ... }:
let
  duckdb = "${self.packages.x86_64-linux.duckdb}/bin/duckdb";
  fixtures = ../../e2e/fixtures;
in {
  imports = [ self.nixosModules.default ];
  networking.hostName = "halt9000-test";
  system.stateVersion = "26.11";
  virtualisation.vmVariant.virtualisation = {
    graphics = false;
    memorySize = 1536;
    restrictNetwork = true;
  };
  services.halt9000 = { enable = true; domain = "localhost"; };
  security.acme.certs = lib.mkForce {};
  systemd.services.halt9000 = {
    environment.LOG_COUNTS = "1";
    serviceConfig = {
      LoadCredential = lib.mkForce [ "cert:${fixtures}/cert.pem" "key:${fixtures}/key.pem" ];
      EnvironmentFile = "/tmp/shared/site.env";
      ExecStartPre = lib.mkAfter [ (pkgs.writeShellScript "register-shop" ''
        ${duckdb} -bail "$DB" "INSERT INTO projects VALUES ('shop', getenv('SITE_ORIGIN'));"
      '') ];
    };
  };

  # Only the test VM can write to the harness's temporary exchange directory.
  systemd.services.export-reports = {
    wantedBy = [ "multi-user.target" ];
    path = [ pkgs.systemd ];
    script = ''
      journalctl -u halt9000 -o cat --no-pager -n all -f > /tmp/shared/counts &
      while ! test -e /tmp/shared/stop; do sleep 0.1; done
      systemctl stop halt9000.socket halt9000.service
      db=/var/lib/halt9000/collector.duckdb
      ${duckdb} -bail "$db" 'CHECKPOINT;'
      cp "$db" /tmp/shared/result.duckdb
      systemctl poweroff --no-block
    '';
  };
}
