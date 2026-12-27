# Сбои чтения или сохранения входа (GitHub, облачный провайдер) в системной
# связке ключей или приватном файле учётных данных. Сохраните ключи и
# значения конфига (allow_plaintext_credentials = true, [github], [coder])
# и переменные окружения GH_TOKEN и GITHUB_TOKEN как есть.

error-credentials-encoding = Неверная кодировка учётных данных GitHub.
error-credentials-io = Нет доступа к приватному файлу учётных данных.
# Только macOS.
error-credentials-keychain-read = Не удалось прочитать запись GitHub в Keychain. Разблокируйте входную связку ключей или задайте GH_TOKEN.
# Только macOS.
error-credentials-keychain-write = Обновление GitHub Keychain не удалось. Разблокируйте входную связку ключей и повторите.
# 0600 — права Unix-файла: читать и писать может только владелец.
error-credentials-permissions = Нет доступа к приватному файлу учётных данных. Требуется принадлежащая пользователю папка и обычный файл с правами 0600; символические ссылки отклоняются.
error-credentials-policy = Нет безопасного хранилища учётных данных. Явно включите allow_plaintext_credentials = true в таблице [github] или [coder], либо используйте GH_TOKEN / GITHUB_TOKEN для GitHub.
# Только Linux.
error-credentials-secret-service-read = Не удалось прочитать вход GitHub из связки ключей рабочего стола. Разблокируйте связку ключей или задайте GH_TOKEN.
# Только Linux. Secret Service — протокол связки ключей рабочего стола;
# GNOME Keyring, KWallet и KeePassXC — программы, которые его предоставляют.
error-credentials-secret-service-unavailable = Связка ключей рабочего стола (Secret Service) не запущена. Запустите GNOME Keyring, KWallet или KeePassXC, либо задайте [github] allow_plaintext_credentials = true, либо используйте GH_TOKEN / GITHUB_TOKEN.
# Только Linux.
error-credentials-secret-service-write = Обновление связки ключей GitHub не удалось. Разблокируйте связку ключей рабочего стола и повторите.
error-credentials-unsupported = На этой платформе нет хранилища учётных данных GitHub. Используйте GH_TOKEN / GITHUB_TOKEN.

# Только Windows.
error-credentials-credential-manager-read = Не удалось прочитать сохранённый вход из Windows Credential Manager. Войдите снова или задайте GH_TOKEN для GitHub.
# Только Windows.
error-credentials-credential-manager-write = Обновление Windows Credential Manager не удалось. Повторите попытку.
