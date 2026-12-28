# Empacota o que packaging/linux/install.sh montou; chamado por build.sh.
Name:           rustclipper
Version:        %{ver}
Release:        1
Summary:        Screen recorder with instant replay
License:        MIT
URL:            https://github.com/FreezaMotoqueiro/RustClipper
Requires:       gstreamer1-plugins-base gstreamer1-plugins-good gstreamer1-plugins-bad-free pipewire-gstreamer
Recommends:     gstreamer1-plugins-ugly gstreamer1-plugin-libav gstreamer1-plugin-openh264 xdg-desktop-portal polkit

%description
Records the screen, games and separate audio tracks, and keeps the last
moments in memory so they can be saved after they happen.

%install
cp -a %{staged}/. %{buildroot}/

%files
%license /usr/share/licenses/rustclipper/LICENSE
%doc /usr/share/doc/rustclipper
/usr/bin/rustclipper
/usr/lib/rustclipper
/usr/share/rustclipper
/usr/share/polkit-1/actions/*.policy
/usr/share/applications/*.desktop
/usr/share/metainfo/*.xml
/usr/share/icons/hicolor/*/apps/*.png
