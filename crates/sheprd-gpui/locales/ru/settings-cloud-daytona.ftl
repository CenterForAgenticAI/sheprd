# Настройки > Облачные устройства > Daytona. Имена песочниц, регионов и снимков
# приходят из Daytona и остаются как есть.

settings-cloud-daytona-note = Создавайте песочницы Daytona и используйте их как устройства. Sheprd подключается к каждой через SSH-шлюз Daytona по короткоживущему токену; API-ключ никогда не покидает этот компьютер.
settings-cloud-daytona-not-configured = Не настроено. Проверьте URL API, добавьте API-ключ и сохраните.
settings-cloud-daytona-sandboxes = { $count ->
        [one] Подключено. Ключ видит { $count } песочницу.
       [few] Подключено. Ключ видит песочницы: { $count }.
       *[other] Подключено. Ключ видит песочниц: { $count }.
    }
settings-cloud-daytona-key-environment = Задаётся переменной HERDR_DAYTONA_API_KEY, которая имеет приоритет.
settings-cloud-daytona-key-missing = Ещё не сохранён. Создайте его в панели Daytona в разделе API Keys.

## Поля аккаунта: подпись и, если значение не по умолчанию, placeholder.

settings-cloud-daytona-api-url = URL API
settings-cloud-daytona-organization = ID организации
settings-cloud-daytona-organization-placeholder = Необязательно; если пусто — организация ключа по умолчанию
settings-cloud-daytona-region = Регион
settings-cloud-daytona-region-placeholder = Необязательно; если пусто — регион Daytona по умолчанию
settings-cloud-daytona-snapshot = Снимок
settings-cloud-daytona-snapshot-placeholder = Необязательно; если пусто — снимок Daytona по умолчанию

## Новая песочница и устройства Daytona.

settings-cloud-daytona-new-note = Создаёт песочницу со сгенерированным именем и добавляет её как устройство, как только она будет готова.
settings-cloud-daytona-devices = Устройства Daytona
