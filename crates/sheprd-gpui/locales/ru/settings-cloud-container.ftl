# Настройки > Облачные устройства > Контейнер. Имена движков (Docker, Podman),
# их версии и имена контейнеров остаются как есть.

settings-cloud-container-note = Создавайте контейнеры в Docker или Podman на этом компьютере и используйте их как устройства. У каждого свой home-том, лимиты CPU, памяти и процессов; агенты работают от непривилегированного пользователя без доступа к файлам этого компьютера. Контейнеры разделяют ядро этого компьютера: для кода, которому вы не доверяете, используйте провайдера VM.
settings-cloud-container-checking = Поиск Docker или Podman…
settings-cloud-container-engine-running = { $engine } { $version } запущен.

## Поля движка: подпись и, если значение не по умолчанию, placeholder.

settings-cloud-container-engine = Движок
# "docker" и "podman" — то, что принимает поле; оставьте как есть.
settings-cloud-container-engine-placeholder = docker или podman; если пусто — первый установленный
settings-cloud-container-image = Образ
settings-cloud-container-cpus = CPU
settings-cloud-container-memory = Память
settings-cloud-container-auto-stop = Автоостановка
# "never" и значения времени — то, что принимает поле; оставьте как есть.
settings-cloud-container-auto-stop-placeholder = never; или 30m, 2h: остановить, когда агент столько не работал

## Новый контейнер и контейнеры.

settings-cloud-container-new = Новый контейнер
settings-cloud-container-new-note = Создаёт контейнер со сгенерированным именем, при необходимости сначала загружая образ, и добавляет его как устройство, как только в нём запустится Herdr.
settings-cloud-container-install = Установить в него Herdr
settings-cloud-container-create = Создать контейнер
settings-cloud-container-no-window = Откройте главное окно Sheprd, чтобы создать контейнер.
settings-cloud-container-devices = Контейнеры
settings-cloud-container-devices-note = «Удалить» забывает контейнер и оставляет его в движке. Чтобы удалить его вместе с файлами, используйте «Удалить устройство…» в меню боковой панели — сначала будет проверка на незапушенную работу.
settings-cloud-container-stop = Остановить
# Строка контейнера: движок, на котором он работает, затем его состояние.
settings-cloud-container-running = { $engine } · работает
settings-cloud-container-stopped = { $engine } · остановлен
settings-cloud-container-missing = { $engine } · отсутствует в движке
settings-cloud-container-unreachable = { $engine } · движок недоступен
settings-cloud-container-unsaved = Не сохранён здесь
settings-cloud-container-unsaved-note = Sheprd создал эти контейнеры, но у него нет для них устройства — например, если приложение было закрыто во время создания. Добавьте контейнер, чтобы использовать его, или удалите позже из меню боковой панели.
settings-cloud-container-adopt = Добавить
