# Настройки > Облачные устройства > boxd. boxd — название продукта и остаётся
# в нижнем регистре. Имена машин остаются как есть.

settings-cloud-boxd-note = Создавайте машины boxd и используйте их как устройства: полноценные Linux-microVM с постоянным диском, которые запускаются примерно за секунду и засыпают в простое. Sheprd подключается к каждой через exec-поток API, ретранслируемый этим приложением; API-ключ никогда не покидает этот компьютер.
settings-cloud-boxd-not-configured = Не настроено. Проверьте URL API, добавьте API-ключ и сохраните.
settings-cloud-boxd-count = { $count ->
        [one] Подключено. API-ключ видит { $count } машину, созданную здесь.
       [few] Подключено. API-ключ видит машины, созданные здесь: { $count }.
       *[other] Подключено. API-ключ видит машин, созданных здесь: { $count }.
    }
settings-cloud-boxd-api-url = URL API
settings-cloud-boxd-key = API-ключ
settings-cloud-boxd-key-placeholder = API-ключ boxd
settings-cloud-boxd-key-none = API-ключ не сохранён.
settings-cloud-boxd-key-unusable = Не удалось использовать API-ключ: { $error }
settings-cloud-boxd-key-environment = Задаётся переменной HERDR_BOXD_API_KEY, которая имеет приоритет.
settings-cloud-boxd-key-saved = Сохранён. Введите новый ключ, чтобы заменить его.
# `boxd auth keys create` — команда; оставьте как есть.
settings-cloud-boxd-key-missing = Ещё не сохранён. Создайте его в консоли boxd или командой `boxd auth keys create`.
settings-cloud-boxd-forget-key = Забыть API-ключ

## Новая машина и устройства boxd.

settings-cloud-boxd-new = Новая машина
settings-cloud-boxd-new-note = Создаёт машину boxd со сгенерированным именем, устанавливает Herdr после подтверждения и добавляет её как устройство. Машина в standby или hibernated просыпается, когда Sheprd подключается.
settings-cloud-boxd-create = Создать машину
settings-cloud-boxd-no-window = Откройте главное окно Sheprd, чтобы создать машину boxd.
settings-cloud-boxd-devices = Устройства boxd
settings-cloud-boxd-devices-note = «Удалить» забывает машину и оставляет её в boxd. Чтобы удалить её, используйте «Удалить устройство…» в меню боковой панели — сначала будет проверка на незапушенную работу.
