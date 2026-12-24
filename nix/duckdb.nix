# The pinned nixpkgs still ships DuckDB 1.x. Use the same 2.x release for SQL and Rust.
{ pkgs, system }:
let
  releases = builtins.fromJSON (builtins.readFile ./duckdb.json);
  inherit (releases) version;
  release = releases.${system};
  archive = kind: sha256: pkgs.fetchurl {
    url = "https://github.com/duckdb/duckdb/releases/download/v${version}/duckdb-${kind}-${release.platform}.tar.gz";
    inherit sha256;
  };
in pkgs.stdenv.mkDerivation {
  pname = "duckdb";
  inherit version;
  outputs = [ "out" "lib" ];
  outputDev = "lib";
  dontUnpack = true;
  dontStrip = true;
  dontFixup = pkgs.stdenv.hostPlatform.isDarwin;
  nativeBuildInputs = pkgs.lib.optionals pkgs.stdenv.hostPlatform.isLinux [ pkgs.autoPatchelfHook ];
  buildInputs = [ pkgs.stdenv.cc.cc.lib ];
  installPhase = ''
    mkdir -p "$out/bin" "$lib/lib" "$lib/include"
    tar -xzf ${archive "cli" release.cli} -C "$out/bin" duckdb
    tar -xzf ${archive "shared-libs" release.lib}
    mv libduckdb.* "$lib/lib/"
    mv *.h "$lib/include/"
  '';
}
