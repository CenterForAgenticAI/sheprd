# Настройки > Удалённое управление: веб-доступ (`[remote] web_share`),
# веб-приложение этого компьютера по публичному HTTPS-адресу в веб-зоне
# первого реле. Реле маршрутизирует браузеры к нему, но никогда не хранит
# его сертификат.

settings-web-share-title = Веб-доступ
settings-web-share-description = Открывайте веб-приложение этого компьютера из любого браузера по публичному HTTPS-адресу через первое реле.
settings-web-share-note = Раздаёт веб-приложение по публичному адресу в веб-зоне первого реле с сертификатом Let's Encrypt, который хранится только на этом компьютере. Браузерам всё равно нужно сопряжение с кодом, который вы подтверждаете здесь.
# Текущее состояние под переключателем.
settings-web-share-off = Выключено
settings-web-share-not-running = Запустится вместе с удалённым управлением.
settings-web-share-waiting = Ожидание первого реле.
# $relay — адрес реле.
settings-web-share-no-zone = { $relay } не предоставляет веб-доступ.
# $url — адрес веб-доступа.
settings-web-share-issuing = Получение сертификата для { $url }
settings-web-share-ready = { $url }
# $url — адрес веб-доступа; $warning — предупреждение Certificate Transparency.
settings-web-share-ready-warning = { $url } — предупреждение: { $warning }
# $error — что пошло не так.
settings-web-share-failed = Не удалось получить сертификат: { $error }
settings-web-share-copy = Скопировать адрес
