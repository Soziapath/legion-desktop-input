pkgs:
pkgs.writeShellScript "legion-desktop-target" ''
  export PATH="${pkgs.lib.makeBinPath [ pkgs.coreutils pkgs.gnugrep pkgs.systemd ]}"
  ${builtins.readFile ./desktop-target.sh}
''
