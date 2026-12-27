# Настройки > Облачные устройства > OpenSandbox. URL серверов, имена образов и
# песочниц остаются как есть.

settings-cloud-opensandbox-note = Создавайте песочницы на своём сервере OpenSandbox и используйте их как устройства. Sheprd подключается к каждой через поток execd, ретранслируемый этим приложением; API-ключ никогда не покидает этот компьютер.
settings-cloud-opensandbox-not-configured = Не настроено. Проверьте URL сервера, добавьте его API-ключ и сохраните.
settings-cloud-opensandbox-sandboxes = { $count ->
        [one] Подключено. На сервере { $count } песочница, созданная здесь.
       [few] Подключено. На сервере песочницы, созданные здесь: { $count }.
       *[other] Подключено. На сервере песочниц, созданных здесь: { $count }.
    }
settings-cloud-opensandbox-unusable = Не удалось использовать сервер: { $error }
settings-cloud-opensandbox-key-placeholder = API-ключ OpenSandbox
settings-cloud-opensandbox-key-environment = Задаётся переменной HERDR_OPENSANDBOX_API_KEY, которая имеет приоритет.
# `api_key` и sandbox.toml — собственные имена сервера; оставьте как есть.
settings-cloud-opensandbox-key-missing = Ещё не сохранён. Это `api_key` сервера в его sandbox.toml.

## Поля сервера; каждое показывает значение по умолчанию в placeholder.

settings-cloud-opensandbox-url = URL сервера
settings-cloud-opensandbox-image = Образ
settings-cloud-opensandbox-cpu = CPU
settings-cloud-opensandbox-memory = Память

## Новая песочница и устройства OpenSandbox.

settings-cloud-opensandbox-new-note = Создаёт песочницу со сгенерированным именем и без срока действия, держит там сервер Herdr запущенным и добавляет её как устройство.
settings-cloud-opensandbox-devices = Устройства OpenSandbox
settings-cloud-opensandbox-devices-note = «Удалить» забывает песочницу и оставляет её на сервере. Чтобы удалить её, используйте «Удалить устройство…» в меню боковой панели — сначала будет проверка на незапушенную работу.
