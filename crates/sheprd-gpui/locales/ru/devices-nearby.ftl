# «Добавить устройство» > «Sheprd рядом»: другой компьютер с запущенным Sheprd
# в зоне действия Bluetooth или в другой сети. $computer — имя, которое этот
# компьютер даёт себе сам.

devices-nearby-intro = Для компьютера рядом, который находится в другой сети. На нём откройте «Удалённое управление» > «Сопряжение устройства»; после этого он появится здесь, и Sheprd достучится до него через его релеи.
devices-nearby-looking = Поиск компьютеров, показывающих «Сопряжение устройства»…
devices-nearby-pair = Сопряжение
devices-nearby-platform-unsupported = Для поиска компьютеров по Bluetooth нужны macOS, Linux или Windows.
devices-nearby-bluetooth-off = Включите Bluetooth, чтобы найти компьютеры рядом.
devices-nearby-bluetooth-allow = Чтобы находить компьютеры рядом, разрешите Sheprd в «Системные настройки» > «Конфиденциальность и безопасность» > Bluetooth.
devices-nearby-bluetooth-unsupported = У этого компьютера нет Bluetooth, чтобы искать компьютеры рядом.
devices-nearby-unavailable = Bluetooth недоступен в этом окне.
devices-nearby-connecting = Подключение к { $computer }…
# Шесть цифр идут отдельной строкой.
devices-nearby-compare = Проверьте, что { $computer } показывает этот код:
devices-nearby-claiming = Запрос к { $computer } через его релеи…
devices-nearby-waiting = Нажмите «Разрешить» на { $computer }, если коды совпадают.
devices-nearby-saving = Проверка Herdr на { $computer } через его релеи…
devices-nearby-cancel = Отмена
# $error — причина отдельным предложением.
devices-nearby-failed = Сопряжение остановлено: { $error }
devices-nearby-lost = { $computer } потерян по Bluetooth до того, как были показаны коды. Поднесите устройства ближе и попробуйте снова.
devices-nearby-no-herdr = { $computer } сопряжён, но Herdr на нём не отвечает. Откройте на нём Sheprd и сопрягите снова.
devices-nearby-no-answer = { $computer } сопряжён, но до него не удалось достучаться через его релеи. Проверьте, что там включён удалённый вход и что его релеи слушают.
devices-nearby-save-failed = { $computer } сопряжён, но не удалось сохранить: { $error }

## Ссылка для сопряжения — для компьютера в другой сети вне зоны Bluetooth.

devices-nearby-link-intro = Вне зоны Bluetooth? На другом компьютере откройте «Удалённое управление» > «Сопряжение устройства», нажмите «Копировать ссылку» и вставьте ссылку здесь.
devices-nearby-link-placeholder = Ссылка для сопряжения
devices-nearby-link-pair = Сопряжение

## Хосты, обнаруженные через другие подключённые компьютеры и добавленные
## напрямую через релеи.

devices-nearby-hosts-heading = С ваших других хостов
devices-nearby-hosts-checking = Проверка ваших других хостов…
devices-nearby-host-via = на { $host }
devices-nearby-host-add = Добавить
devices-nearby-inspecting = Проверка { $computer } через { $via }…
devices-nearby-enrolling = Добавление { $computer } через { $via }…
devices-nearby-enroll-ssh = Не удалось достучаться до { $computer } с { $via }: { $error }
devices-nearby-enroll-outdated = Обновите Sheprd на { $computer }, прежде чем добавить его через { $via }.
devices-nearby-enroll-no-relay = { $computer } не слушает релей. Включите релеи удалённого управления или запустите там sheprd-relay-agent.
devices-nearby-enroll-peer-missing = На { $via } не установлен sheprd-remote-control, чтобы достучаться до { $computer } через его релей.
devices-nearby-enroll-mismatch = { $via } вернул неожиданную идентичность для { $computer }. Добавление отклонено.
devices-nearby-enroll-empty = пустой ответ
devices-nearby-enroll-missing-login = нет SSH-логина или ключей хоста
devices-nearby-desktop-keys-failed = не удалось выполнить desktop-keys
devices-nearby-desktop-save-failed = не удалось выполнить desktop-save
devices-nearby-enroll-failed = Не удалось добавить { $computer } через { $via }: { $error }
devices-nearby-confirm-host-key = Введите отпечаток SSH-ключа хоста { $computer }, чтобы проверить его перед добавлением через { $via }.
devices-nearby-confirm-host-key-hint = Выполните ssh-keygen -lf { $host_file } на { $computer } и вставьте ниже отпечаток SHA256.
devices-nearby-confirm-host-key-placeholder = SHA256:…
devices-nearby-confirm-host-key-mismatch = Этот отпечаток не совпадает с { $computer }. Проверьте ключ на { $computer } и попробуйте снова.
devices-nearby-confirm-host-key-trust = Доверять и добавить
