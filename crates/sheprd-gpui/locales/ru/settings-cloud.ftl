# Настройки > Облачные устройства: что страница и карточка каждого провайдера
# говорят вокруг своих полей. Имена провайдеров, машин, регионов, размеров и
# образов приходят от провайдеров и остаются как есть. Заголовки раздела и
# карточки «Настройка нового устройства» берутся из settings.ftl.

settings-cloud-unavailable = Облачные устройства недоступны в Windows. Учётные записи всё равно можно редактировать здесь для других систем.
settings-cloud-turned-off = Все облачные провайдеры выключены. Включите «Облачные провайдеры» и нужные вам в «Настройки > Общие», затем перезапустите Sheprd.
settings-cloud-remove = Удалить
settings-cloud-none-yet = Пока пусто.

## Общее для карточек провайдеров.

settings-cloud-checking = Проверка…
# Заголовок карточки провайдера, который ещё пробуют.
settings-cloud-experimental = { $provider } (экспериментально)
settings-cloud-save = Сохранить
settings-cloud-cancel = Отмена
settings-cloud-install-herdr = Установить Herdr, если его нет
settings-cloud-install-herdr-in-it = Установить в него Herdr, если его нет
settings-cloud-new-sandbox = Новая песочница
settings-cloud-create-sandbox = Создать песочницу
settings-cloud-finish-setup = Завершить настройку
# Задача, которую выполняет главное окно; $name — имя нового устройства.
settings-cloud-creating = Создание { $name }. Ход выполнения виден в выборе устройства.
settings-cloud-setting-up = Настройка { $name }. Ход выполнения виден в выборе устройства.
settings-cloud-no-window-sandbox = Откройте главное окно Sheprd, чтобы создать песочницу.
# API-ключ или токен аккаунта, хранящийся в хранилище учётных данных.
settings-cloud-api-key = API-ключ
settings-cloud-forget-key = Забыть ключ
settings-cloud-key-saved = Сохранён. Введите новый ключ, чтобы заменить его.
settings-cloud-key-missing = API-ключ не сохранён.
settings-cloud-key-unreadable = Не удалось прочитать API-ключ: { $error }
settings-cloud-key-unusable = Не удалось использовать API-ключ: { $error }
settings-cloud-key-store-unavailable = Хранилище учётных данных недоступно. Сохранённые устройства всё равно можно удалить.
# Значение по умолчанию среди вариантов размера или образа; $choice — его имя.
settings-cloud-default-choice = { $choice } (по умолчанию)
# Удаление машины устройства у провайдера; $name — имя устройства.
settings-cloud-remove-ask = Удалить…
settings-cloud-remove-from-herdr = Удалить только из Sheprd
settings-cloud-deleted = { $name } удалён.
settings-cloud-delete-failed = Не удалось удалить { $name }: { $error }

## Настройка нового устройства.

settings-cloud-setup-run = Запустить скрипт настройки при подключении
settings-cloud-setup-note = Запускается один раз, во вкладке настройки, при первом подключении нового облачного устройства: сначала агенты, включённые здесь, затем скрипт настройки из [cloud] в файле конфигурации. Таблица провайдера, например [cloud.coder], заменяет любое из них.
# $agent — название продукта агента, например Claude Code.
settings-cloud-setup-install = Установить { $agent }
settings-cloud-setup-none = Собственного скрипта настройки нет.
# Под первыми строками пользовательского скрипта: сколько строк ещё.
settings-cloud-setup-more = { $count ->
        [one] … ещё { $count } строка
       [few] … ещё строки: { $count }
       *[other] … ещё строк: { $count }
    }
settings-cloud-setup-edit = Редактировать скрипт настройки в файле конфигурации

## Образы: образ песочницы каждого проекта у провайдера.

settings-cloud-images = Образы
# $provider — ключ конфигурации провайдера, определяющий, как он называет машину.
settings-cloud-images-note = { $provider ->
        [daytona] Образ каждого проекта, собранный из его .herdr/sandbox/Dockerfile или dev container с добавленным Herdr. Новая песочница проекта запускается из его образа, а изменённый рецепт собирает новый. Соберите заранее из меню рабочего пространства через «Собрать образы песочниц».
       *[other] Образ каждого проекта, собранный из его .herdr/sandbox/Dockerfile или dev container с добавленным Herdr. Новый контейнер проекта запускается из его образа, а изменённый рецепт собирает новый. Соберите заранее из меню рабочего пространства через «Собрать образы песочниц».
    }
# $project — имя проекта, $path — его папка.
settings-cloud-image-build-error = { $project }: { $error } Откройте { $path } в окне, чтобы собрать его образ.
settings-cloud-image-no-window = Откройте главное окно Sheprd, чтобы собирать образы.
# $image — тег образа; $built — когда он был собран, сообщение «… назад».
settings-cloud-image-ready = Готов · { $image } · собран { $built }
settings-cloud-image-failed = Сборка не удалась { $built }
settings-cloud-image-log = Журнал
settings-cloud-image-hide-log = Скрыть журнал
settings-cloud-image-build = Собрать сейчас
settings-cloud-image-reset = Сбросить
settings-cloud-image-delete = Удалить образ
settings-cloud-image-reset-confirm = Удаляет образ здесь; при следующем создании машины для этого проекта он соберётся снова. Нажмите «Удалить образ» для подтверждения.
