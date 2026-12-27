# Настройки > Облачные устройства > Sprites, постоянные машины Fly. Имена
# sprite остаются как есть.

settings-cloud-sprites-note = Создавайте sprite в Fly и используйте их как устройства: постоянные Linux-машины, которые засыпают в простое и просыпаются при следующей команде. Sheprd подключается к каждой через exec-поток API, ретранслируемый этим приложением; токен никогда не покидает этот компьютер.
settings-cloud-sprites-not-configured = Не настроено. Проверьте URL API, добавьте токен и сохраните.
settings-cloud-sprites-count = { $count ->
        [one] Подключено. Токен видит { $count } sprite, созданный здесь.
       [few] Подключено. Токен видит sprite, созданные здесь: { $count }.
       *[other] Подключено. Токен видит sprite, созданных здесь: { $count }.
    }
settings-cloud-sprites-api-url = URL API
settings-cloud-sprites-token = API-токен
settings-cloud-sprites-token-placeholder = API-токен Sprites
settings-cloud-sprites-token-none = API-токен не сохранён.
settings-cloud-sprites-token-unusable = Не удалось использовать API-токен: { $error }
settings-cloud-sprites-token-environment = Задаётся переменной HERDR_SPRITES_TOKEN, которая имеет приоритет.
settings-cloud-sprites-token-saved = Сохранён. Введите новый токен, чтобы заменить его.
# `sprite org auth` — команда; оставьте как есть.
settings-cloud-sprites-token-missing = Ещё не сохранён. Создайте его командой `sprite org auth` или в панели Sprites.
settings-cloud-sprites-forget-token = Забыть токен

## Новый sprite и устройства Sprites.

settings-cloud-sprites-new = Новый sprite
settings-cloud-sprites-new-note = Создаёт sprite со сгенерированным именем, запускает там сервер Herdr как службу, чтобы он возвращался после каждого сна, и добавляет его как устройство.
settings-cloud-sprites-create = Создать sprite
settings-cloud-sprites-no-window = Откройте главное окно Sheprd, чтобы создать sprite.
settings-cloud-sprites-devices = Устройства Sprites
settings-cloud-sprites-devices-note = «Удалить» забывает sprite и оставляет его в Fly. Чтобы удалить его, используйте «Удалить устройство…» в меню боковой панели — сначала будет проверка на незапушенную работу.
