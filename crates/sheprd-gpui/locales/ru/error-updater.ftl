# Ошибки встроенного обновления приложения: проверка, загрузка и установка
# обновлений. Номера версий, вывод команд и коды завершения сохраняются как есть.

# $status — код состояния HTTP, например 404.
error-updater-http-status = Запрос обновления вернул HTTP { $status }
# $time — локальное время, например 14:05, когда GitHub снова примет запросы.
error-updater-rate-limited-until = Достигнут лимит GitHub. Повторите после { $time }
error-updater-rate-limited = Достигнут лимит GitHub. Повторите позже
# $status — как завершилась команда, словами системы, например "exit status: 1".
error-updater-validation-failed = Команда проверки обновления завершилась с ошибкой ({ $status })
# $field — отсутствующее поле подписи codesign, например TeamIdentifier=.
error-updater-missing-signature-field = Отсутствует поле подписи кода { $field }
# $status — как завершился установщик; $detail — его собственный вывод.
error-updater-package-failed = Установка пакета не удалась ({ $status }): { $detail }
# $status — как завершился brew; $detail — его собственный вывод.
error-updater-brew-failed = Команда Homebrew завершилась с ошибкой ({ $status }): { $detail }
# $installed, $current и $expected — версии релиза, например 20260921.2.
error-updater-brew-stale = После обновления Homebrew установлен cask { $installed }; он должен быть новее { $current } и не ниже ожидаемого релиза { $expected }
# $status — как завершилась команда.
error-updater-relaunch-failed = Не удалось подготовить перезапуск через Dock ({ $status })
error-updater-io = Ошибка файловой системы или канала ввода-вывода при обновлении
error-updater-json = Некорректный JSON запроса обновления
error-updater-manifest-json = Некорректный манифест обновления
error-updater-release-json = Некорректные метаданные релиза GitHub
error-updater-public-key = Некорректный публичный ключ обновления
error-updater-signature-length = Некорректная длина подписи
error-updater-signature = Не удалось проверить подпись манифеста обновления
error-updater-http = HTTPS-запрос обновления не удался
error-updater-read-update = Не удалось прочитать обновление
error-updater-read-archive = Не удалось прочитать архив
error-updater-write-archive = Не удалось записать архив
error-updater-create-archive = Не удалось создать архив обновления
error-updater-sync-archive = Не удалось синхронизировать архив обновления
error-updater-open-archive = Не удалось открыть архив обновления
error-updater-cancelled = Обновление отменено
error-updater-validation-timeout = Время проверки обновления истекло
error-updater-helper-timeout = Время ожидания помощника обновления истекло
error-updater-validation-encoding = Вывод проверки не в UTF-8
error-updater-effective-uid = Не удалось определить эффективный UID
error-updater-unsafe-installation = Небезопасный путь установки или путь, не принадлежащий пользователю
error-updater-lock-contended = Другой процесс обновления уже владеет этой установкой
error-updater-replacement-rollback = Замена не удалась; откат не удался; данные для восстановления сохранены
error-updater-replacement-cleanup = Замена не удалась; очистка резервной копии не удалась; данные для восстановления сохранены
error-updater-restart-recovery = Перезапуск не удался; данные для восстановления сохранены
error-updater-record-outcome = Обновление не удалось; не удалось записать результат восстановления
error-updater-invalid-hex = Ожидалось 64 строчных шестнадцатеричных символа
error-updater-unsupported-target = Неподдерживаемая цель обновления
error-updater-manifest-schema = Некорректная схема или версия манифеста обновления
error-updater-manifest-asset-count = Некорректное количество артефактов в манифесте обновления
error-updater-manifest-asset = Некорректное имя артефакта обновления или дублирующаяся цель
error-updater-archive-size = Размер архива обновления выходит за допустимые пределы
error-updater-manifest-bounds = Некорректный размер манифеста или ожидаемая версия
error-updater-manifest-version = Версия манифеста обновления не совпадает с релизом
error-updater-untrusted-url = URL обновления находится вне разрешённых HTTPS-хостов
error-updater-invalid-redirect = Отсутствует или некорректен редирект обновления
error-updater-redirect-limit = Слишком много редиректов обновления
error-updater-response-limit = Ответ обновления превышает лимит размера
error-updater-metadata-limit = Метаданные релиза превышают лимит размера
error-updater-unstable-release = Релиз GitHub не является стабильным релизом формата vYYYYMMDD.COUNTER
error-updater-no-published-release = В GitHub нет опубликованного релиза формата vYYYYMMDD.COUNTER
error-updater-release-asset-count = В релизе GitHub слишком много артефактов
error-updater-release-asset = Некорректные метаданные артефакта релиза GitHub
error-updater-current-version = У текущей сборки нет корректной версии релиза
error-updater-release-version = Некорректная версия релиза
error-updater-missing-signed-metadata = В релизе отсутствуют подписанные метаданные обновления
error-updater-missing-package-metadata = В этом релизе нет подписанных метаданных Linux-пакета. Установите его из Manual Releases или проверьте наличие более нового релиза
error-updater-unknown-package = Ни один поддерживаемый менеджер пакетов не владеет этим исполняемым файлом. Установите релизный .deb, .rpm или пакет Arch, либо используйте автономную копию в HOME
error-updater-package-changed = Установленный пакет изменился во время подготовки обновления. Проверьте обновления снова
error-updater-missing-policy-kit = Для установки пакетов требуется /usr/bin/pkexec и запущенный агент аутентификации PolicyKit рабочего стола
error-updater-package-command = Не удалось запустить установщик пакетов
error-updater-package-authorization = Установка пакета не была авторизована. Повторите попытку и подтвердите системный запрос аутентификации
error-updater-package-elevation = Помощник пакетов должен быть авторизован через PolicyKit для пользователя, не являющегося root
error-updater-unsafe-package-helper = Для обновления пакетов требуется доверенный /usr/bin/herdr-gpui, принадлежащий root, и хранилище установщика, принадлежащее root
error-updater-package-version = Менеджер пакетов завершился, но установленная версия не совпадает с обновлением
error-updater-signed-metadata-size = Некорректный размер подписанных метаданных
error-updater-missing-platform-asset = В релизе нет обновления для этой платформы
error-updater-archive-metadata = Подписанный архив не соответствует метаданным релиза GitHub
error-updater-host-archive-layout = Архив сборки хоста не начинается с подписанного манифеста
error-updater-host-archive-expanded = Архив сборки хоста содержит больше, чем его подписанные сборки
error-updater-archive-exceeds-size = Архив обновления превышает подписанный размер
error-updater-archive-digest = Размер архива обновления или SHA-256 не совпадает
error-updater-offer-asset = Артефакт предложения обновления не соответствует манифесту или платформе
error-updater-missing-offer = Сначала проверьте наличие релиза перед загрузкой
error-updater-missing-prepared = Загрузите и проверьте обновление перед установкой
error-updater-missing-validation-pipes = Отсутствуют каналы вывода проверки
error-updater-validation-output-limit = Вывод проверки обновления превысил лимит
error-updater-relative-installation = Путь установки должен быть абсолютным
error-updater-noncanonical-installation = Неканонический путь установки
error-updater-symlinked-installation = Путь установки является символической ссылкой
error-updater-unsafe-mac-parent = Родительский каталог установки macOS должен принадлежать пользователю/root и не должен быть доступен для записи всем
error-updater-package-managed = Установки, управляемые пакетным менеджером, нельзя обновлять самостоятельно
error-updater-unsafe-brew = Небезопасная установка Homebrew или установка, не принадлежащая пользователю
error-updater-brew-timeout = Homebrew не завершился вовремя
error-updater-brew-version = Homebrew не сообщил установленную версию cask
error-updater-missing-cask = Homebrew больше не управляет этой установкой
error-updater-relaunch-missing = Homebrew не оставил работоспособное приложение для перезапуска
error-updater-outside-home = Автономные обновления Linux требуют установки в HOME
error-updater-missing-executable-parent = Нет родительского каталога исполняемого файла
error-updater-not-standalone = Установка должна быть обычным автономным исполняемым файлом
error-updater-local-build = Обновления отключены для локальных сборок
error-updater-root-user = Обновление от имени root не поддерживается
error-updater-unsupported-platform = Неподдерживаемая платформа установки
error-updater-not-herdr-bundle = Это не установленное приложение Sheprd или устаревшее приложение Herdr
error-updater-missing-home = HOME не задан
error-updater-missing-installation-parent = Нет родительского каталога установки
error-updater-not-executable = Установленный файл не является исполняемым
error-updater-missing-installation-name = Нет имени установки
error-updater-unsafe-lock = Небезопасная блокировка обновления
error-updater-bundle-version = Версия bundle отличается от подписанного манифеста
error-updater-bundle-identifier = Установленный или кандидата bundle не является so.pen.herdr-gpui
error-updater-stale-request = Запрос обновления устарел или не относится к более новому релизу
error-updater-archive-entry-limit = Слишком много записей в архиве
error-updater-archive-path = Небезопасный или дублирующийся путь в архиве
error-updater-linux-payload = Архив Linux должен содержать ровно исполняемый файл релиза
error-updater-outside-bundle = Архив находится вне bundle приложения
error-updater-expanded-archive-limit = Распакованный архив превышает лимит
error-updater-missing-link-target = Отсутствует цель ссылки
error-updater-archive-symlink = Небезопасная символическая ссылка в архиве
error-updater-directory-data = Каталог содержит данные
error-updater-missing-archive-parent = Отсутствует родительский каталог архива
error-updater-payload-not-executable = Файл релиза не является исполняемым
error-updater-archive-entry-type = Неподдерживаемый тип записи архива
error-updater-trailing-archive-data = Лишние данные в конце архива
error-updater-archive-symlink-parent = Архив записывает данные под символической ссылкой
error-updater-missing-symlink-parent = Отсутствует родительский каталог символической ссылки
error-updater-symlink-escape = Цепочка символических ссылок выходит за пределы bundle
error-updater-empty-archive = Пустой архив обновления
error-updater-bundle-not-executable = Исполняемый файл bundle не является исполняемым
error-updater-signing-identity-changed = Идентификатор подписи кода обновления изменился
error-updater-unauthenticated-offer = Предложение отличается от аутентифицированного манифеста
error-updater-restart-arguments-limit = Аргументы перезапуска превышают лимит
error-updater-request-limit = Слишком большой запрос обновления
error-updater-malformed-request = Некорректный запрос обновления
error-updater-missing-control-pipe = Отсутствует управляющий канал помощника
error-updater-helper-owner-stopped = Владелец помощника обновления остановился
error-updater-missing-helper-output = Отсутствует stdout помощника
error-updater-helper-not-ready = Помощник обновления не стал готов
error-updater-recovery-exists = Путь восстановления уже существует
error-updater-missing-destination-parent = Нет родительского каталога назначения
error-updater-recovery-changed = Установка или резервная копия изменилась; данные для восстановления сохранены
error-updater-stage-location = Промежуточная область не находится рядом с установкой
error-updater-stage-permissions = Промежуточная область не является приватной
error-updater-commit-barrier = Барьер фиксации обновления истёк по времени или отключился
error-updater-not-committed = Обновление не было зафиксировано
error-updater-installation-changed = Установка изменилась во время обновления
error-updater-missing-installer-metadata = В этом релизе нет подписанных метаданных установщика Windows. Скачайте его с GitHub или проверьте наличие более нового релиза
error-updater-start = Не удалось запустить обновление
error-updater-worker-stopped = Рабочий процесс обновления остановился
error-updater-cancel-unacknowledged = Рабочий процесс обновления не смог подтвердить отмену

# Почему «Обновления приложения» никогда не проверяются (после «Встроенные обновления недоступны:»).
error-updater-disabled-local-build = Встроенные обновления требуют релизную сборку со встроенным ключом проверки обновлений. Локальные сборки и тестовые фикстуры никогда не проверяются автоматически.
error-updater-disabled-platform = Для этой платформы нет автономного обновления. Используйте менеджер пакетов или скачайте поддерживаемый релиз.
# Начинается со строчной буквы, так как следует после двоеточия.
error-updater-disabled-app-store = эта копия получена из Mac App Store, который устанавливает обновления сам.
# Начинается со строчной буквы, так как следует после двоеточия.
error-updater-disabled-secondary = другое окно в этом процессе управляет обновлениями приложения. Используйте окно, которое было открыто первым.

# Только Windows: почему установщик обновления не удалось проверить или запустить.
error-updater-windows-location = Встроенные обновления заменяют копию, установленную в %LOCALAPPDATA%\Programs\Herdr UI, а эта запущена из другого места. Скачайте новый релиз с GitHub
error-updater-windows-local-app-data = %LOCALAPPDATA% не задан, поэтому установленную копию нельзя найти
error-updater-windows-missing-publisher = В этой сборке не указан издатель Windows для проверки установщиков обновлений. Скачайте новый релиз с GitHub
error-updater-windows-installer-path = Путь к установщику обновления нельзя передать в Windows
# $code — код ошибки Windows в шестнадцатеричном виде, например 0x800b0100.
error-updater-windows-untrusted = Windows не доверяет подписи установщика обновления ({ $code })
error-updater-windows-missing-signer = Windows проверила установщик обновления, но не сообщила подписавшего
# $found — имя в подписи установщика, в кавычках.
error-updater-windows-signer = Установщик обновления подписан { $found }, а не издателем Sheprd
error-updater-windows-launch = Не удалось запустить установщик обновления

error-updater-pacman-managed = Обновляйте Sheprd через службу пакетов. На Omarchy выполните `omarchy update`.
