Name: gitrill
Version: %{app_version}
Release: 1
Summary: Desktop Git client
License: Apache-2.0
URL: https://github.com/Airnan946/gitrill
Requires: git >= 2.25.1, fontconfig, libxkbcommon-x11, libX11-xcb, libXcursor, libXi, libXrandr
Requires: libwayland-client.so.0()(64bit)

%description
GitRill is a desktop Git client for browsing history, staging changes and managing branches.

%install
mkdir -p "%{buildroot}/usr"
cp -a "%{payload}/." "%{buildroot}/usr/"

%files
/usr/bin/gitrill
/usr/share/applications/cn.airnan.gitrill.desktop
/usr/share/icons/hicolor/1024x1024/apps/gitrill.png
/usr/share/doc/gitrill
