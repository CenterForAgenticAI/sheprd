# Pages an agent on another device asks this app to open, through the
# sheprd command there. These are brief notices over the terminal.

# $device is the device's name.
remote-browser-bad-address = Агент на { $device } запросил адрес, который нельзя открыть
# $address is the page's address on the device's own loopback.
remote-browser-needs-ssh = Агент на { $device } запросил { $address }, который может перенаправить только сохранённый SSH-хост
remote-browser-too-many-forwards = Слишком много страниц ждут перенаправления
remote-browser-forward-timeout = Порт { $port } слишком долго перенаправлялся
remote-browser-too-many-tabs = Открыто слишком много вкладок браузера
# $device is the device's name; $path is the file's path on it.
remote-browser-file-unsupported = Агент на { $device } запросил показать { $path }, который этот компьютер не может оттуда получить
