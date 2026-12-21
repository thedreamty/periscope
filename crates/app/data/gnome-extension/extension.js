import GLib from 'gi://GLib';
import Gio from 'gi://Gio';
import GObject from 'gi://GObject';

import {Extension} from 'resource:///org/gnome/shell/extensions/extension.js';
import * as Main from 'resource:///org/gnome/shell/ui/main.js';
import * as PopupMenu from 'resource:///org/gnome/shell/ui/popupMenu.js';
import {QuickMenuToggle, SystemIndicator} from 'resource:///org/gnome/shell/ui/quickSettings.js';

function getSettingsPath() {
    const configHome = GLib.getenv('XDG_CONFIG_HOME')
        || GLib.build_filenamev([GLib.get_home_dir(), '.config']);
    return GLib.build_filenamev([configHome, 'periscope', 'settings.json']);
}

function getPeriscopeBin() {
    const localBin = GLib.build_filenamev([GLib.get_home_dir(), '.local', 'bin', 'periscope']);
    if (GLib.file_test(localBin, GLib.FileTest.IS_EXECUTABLE))
        return localBin;
    return 'periscope';
}

function readSettings() {
    const path = getSettingsPath();
    try {
        const [ok, bytes] = GLib.file_get_contents(path);
        if (!ok)
            return {language: 'Auto', recent_devices: []};
        const text = new TextDecoder('utf-8').decode(bytes);
        const parsed = JSON.parse(text);
        return {
            language: parsed.language ?? 'Auto',
            recent_devices: Array.isArray(parsed.recent_devices) ? parsed.recent_devices : [],
        };
    } catch (_e) {
        return {language: 'Auto', recent_devices: []};
    }
}

function isRussian(settings) {
    if (settings.language === 'Ru')
        return true;
    if (settings.language === 'En')
        return false;
    const env = GLib.getenv('LC_ALL') || GLib.getenv('LC_MESSAGES') || GLib.getenv('LANG') || '';
    return env.toLowerCase().startsWith('ru');
}

function launchPeriscope(args) {
    try {
        const argv = [getPeriscopeBin(), ...args];
        Gio.Subprocess.new(argv, Gio.SubprocessFlags.NONE);
    } catch (e) {
        logError(e, 'Periscope Quick Connect failed to launch periscope');
    }
}

const PeriscopeToggle = GObject.registerClass(
class PeriscopeToggle extends QuickMenuToggle {
    _init() {
        super._init({
            title: 'Periscope',
            iconName: 'phone-symbolic',
            toggleMode: false,
        });

        this._refreshMenu();

        this.connect('clicked', () => {
            Main.panel.closeQuickSettings();
            launchPeriscope(['--connect-last']);
        });

        this.menu.connect('open-state-changed', (_menu, isOpen) => {
            if (isOpen)
                this._refreshMenu();
        });
    }

    _refreshMenu() {
        const settings = readSettings();
        const ru = isRussian(settings);
        const devices = settings.recent_devices;

        if (devices.length > 0) {
            const first = devices[0];
            this.subtitle = first.name || first.serial;
        } else {
            this.subtitle = ru ? 'Подключить' : 'Connect';
        }

        this.menu.setHeader('phone-symbolic', 'Periscope', this.subtitle);
        this.menu.removeAll();

        if (devices.length > 0) {
            for (const dev of devices) {
                const label = dev.name || dev.serial;
                const transport = dev.is_wireless ? 'Wi-Fi' : 'USB';
                const item = new PopupMenu.PopupMenuItem(`${label}  ·  ${transport}`);
                item.connect('activate', () => {
                    Main.panel.closeQuickSettings();
                    launchPeriscope(['--connect', dev.serial]);
                });
                this.menu.addMenuItem(item);
            }
            this.menu.addMenuItem(new PopupMenu.PopupSeparatorMenuItem());
        } else {
            const empty = new PopupMenu.PopupMenuItem(
                ru ? 'Нет недавних устройств' : 'No recent devices',
                {reactive: false}
            );
            this.menu.addMenuItem(empty);
            this.menu.addMenuItem(new PopupMenu.PopupSeparatorMenuItem());
        }

        const openItem = new PopupMenu.PopupMenuItem(ru ? 'Открыть Periscope' : 'Open Periscope');
        openItem.connect('activate', () => {
            Main.panel.closeQuickSettings();
            launchPeriscope([]);
        });
        this.menu.addMenuItem(openItem);
    }
});

const PeriscopeIndicator = GObject.registerClass(
class PeriscopeIndicator extends SystemIndicator {
    _init() {
        super._init();
        this._toggle = new PeriscopeToggle();
        this.quickSettingsItems.push(this._toggle);
    }

    destroy() {
        this._toggle.destroy();
        super.destroy();
    }
});

export default class PeriscopeQuickExtension extends Extension {
    enable() {
        this._indicator = new PeriscopeIndicator();
        Main.panel.statusArea.quickSettings.addExternalIndicator(this._indicator);
    }

    disable() {
        this._indicator?.destroy();
        this._indicator = null;
    }
}
