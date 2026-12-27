# Настройки > Облачные устройства > Coder. Имена пользователей, рабочих пространств
# и развёртываний приходят из Coder и остаются как есть.

settings-cloud-coder-note = Создавайте рабочие пространства Coder из выбора устройства и используйте их как устройства. Зарегистрируйте в Coder OAuth2-приложение с redirect URI ниже; в развёртывании должен быть включён эксперимент oauth2.
settings-cloud-coder-not-configured = Не настроено. Укажите развёртывание и его OAuth-приложение, затем сохраните.
settings-cloud-coder-waiting-for-browser = Ожидание браузера…
settings-cloud-coder-finish-in-browser = Завершите вход в браузере…
settings-cloud-coder-not-signed-in = Вход не выполнен
settings-cloud-coder-signed-in-as = Выполнен вход как { $user }
# $reason — почему Coder не смог сообщить, кто вошёл в систему.
settings-cloud-coder-unreadable = Вход выполнен; не удалось прочитать аккаунт: { $reason }
settings-cloud-coder-sign-in = Войти
settings-cloud-coder-sign-out = Выйти

## Поля развёртывания: подпись и placeholder.

settings-cloud-coder-url = URL развёртывания
settings-cloud-coder-client-id = ID клиента OAuth
settings-cloud-coder-client-id-placeholder = client ID OAuth2-приложения
settings-cloud-coder-redirect = URI перенаправления
settings-cloud-coder-organization = Организация
settings-cloud-coder-organization-placeholder = Необязательно; если пусто — ваша организация по умолчанию
settings-cloud-coder-prefix = Префикс имени рабочего пространства
settings-cloud-coder-prefix-placeholder = Необязательно; если пусто — herdr
settings-cloud-coder-cli = coder CLI
settings-cloud-coder-cli-placeholder = Необязательно; если пусто — ищется в PATH
settings-cloud-coder-secret = Секрет клиента OAuth
settings-cloud-coder-secret-environment = Задаётся переменной HERDR_CODER_OAUTH_CLIENT_SECRET, которая имеет приоритет.
settings-cloud-coder-secret-config = Задаётся параметром [coder] oauth_client_secret в файле конфигурации, который имеет приоритет.
settings-cloud-coder-secret-saved = Сохранён. Введите новый secret, чтобы заменить его.
settings-cloud-coder-secret-missing = Ещё не сохранён. Для входа Coder требует его.
settings-cloud-coder-forget-secret = Забыть secret

## Устройства Coder.

settings-cloud-coder-devices = Устройства Coder
settings-cloud-coder-none-yet = Пока пусто. Добавьте устройство из Coder через «Добавить устройство…».
settings-cloud-coder-remove-note = «Удалить» убирает устройство из этого списка и оставляет его рабочее пространство запущенным в Coder. «Уничтожить» удаляет рабочее пространство в Coder.
settings-cloud-coder-destroy = Уничтожить…
settings-cloud-coder-destroy-confirm = Уничтожить рабочее пространство
# $workspace — имя рабочего пространства в Coder.
settings-cloud-coder-destroy-warning = «Уничтожить» удаляет рабочее пространство { $workspace } и его диск в Coder, а также убирает его здесь. Это действие нельзя отменить.
settings-cloud-coder-destroy-contacting = Подключение к Coder…
settings-cloud-coder-destroy-waiting = Ожидание завершения текущей сборки рабочего пространства…
settings-cloud-coder-destroy-queued = Поставлено в очередь в Coder…
settings-cloud-coder-destroy-deleting = Удаление рабочего пространства…
# $name — имя устройства.
settings-cloud-coder-destroyed = { $name } уничтожен.
settings-cloud-coder-destroy-failed = Не удалось уничтожить { $name }: { $error }
