%global debug_package %{nil}
%global _build_id_links none
Name: briskmic
Version: __VERSION__
Release: __RELEASE__
Summary: Android phone as microphone and speakers for Linux
License: MIT
BuildArch: x86_64
ExclusiveArch: x86_64
AutoReqProv: no
Requires: glibc, libgcc, pipewire-libs
Recommends: pipewire, wireplumber
Suggests: android-tools, libsecret, xdg-desktop-portal

%description
briskmic links an Android phone with a Linux computer over Wi-Fi or USB
and exposes briskmic Microphone and briskmic Speakers through PipeWire.

%install
mkdir -p %{buildroot}
cp -a %{briskmic_stage}/usr %{buildroot}/usr

%files
%dir /usr/share/doc/briskmic
/usr/bin/briskmic
/usr/share/applications/briskmic.desktop
/usr/share/doc/briskmic/USER-GUIDE.md
/usr/share/doc/briskmic/USER-GUIDE-EN.md
/usr/share/doc/briskmic/LICENSE
/usr/share/icons/hicolor/*/apps/briskmic.png
/usr/share/icons/hicolor/scalable/apps/briskmic.svg

%changelog
* Tue Dec 22 2026 briskmic maintainers <maintainers@briskmic.invalid> - __VERSION__-__RELEASE__
- Packaging recipe for briskmic application and user guides
