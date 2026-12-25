# Настройки > Облачные устройства > Azure. Имена размеров, регионов, групп и машин
# приходят из Azure и от пользователя и остаются как есть. $kind — `vm` или
# `sandbox`, то есть тип машины устройства.

settings-cloud-azure-note = VM и песочницы Container Apps в одной подписке Azure, используемые как устройства. К VM подключение идёт по SSH; к песочницам — через плоскость данных Azure.

## Поля аккаунта: подпись и placeholder.

settings-cloud-azure-subscription = ID подписки
settings-cloud-azure-subscription-placeholder = UUID подписки Azure
settings-cloud-azure-group = Группа ресурсов
settings-cloud-azure-group-placeholder = По умолчанию: herdr-devices
settings-cloud-azure-location = Расположение
settings-cloud-azure-location-placeholder = По умолчанию: centralus
settings-cloud-azure-vm-size = Размер VM
settings-cloud-azure-vm-size-placeholder = По умолчанию: Standard_D2plds_v6
settings-cloud-azure-auto-stop = Автоостановка
# "never" и значения времени — то, что принимает поле; оставьте как есть.
settings-cloud-azure-auto-stop-placeholder = never или время простоя до удаления простаивающей VM (например 30m, 1h, 2h)
settings-cloud-azure-tenant = ID тенанта
settings-cloud-azure-tenant-placeholder = Необязательно: UUID тенанта Service Principal
settings-cloud-azure-sandbox-group = Группа песочниц
settings-cloud-azure-sandbox-group-placeholder = По умолчанию: herdr-sandboxes
settings-cloud-azure-sandbox-region = Регион песочницы
settings-cloud-azure-sandbox-region-placeholder = По умолчанию: как «Расположение»
settings-cloud-azure-sandbox-image = Образ песочницы
settings-cloud-azure-sandbox-image-placeholder = Публичный образ диска. По умолчанию: ubuntu
settings-cloud-azure-client-id = ID клиента
settings-cloud-azure-client-id-placeholder = Необязательно: UUID приложения Service Principal
settings-cloud-azure-secret = Секрет клиента
settings-cloud-azure-secret-placeholder = Client secret (скрыт)

## Как выполняется вход в аккаунт.

settings-cloud-azure-cli-detected = Обнаружен Azure CLI (`az`). Введите ID подписки или нажмите «Сохранить», чтобы использовать активный аккаунт CLI.
settings-cloud-azure-not-configured = Не настроено. Введите ID подписки и учётные данные, затем нажмите «Сохранить».
settings-cloud-azure-signed-in-cli = Аутентификация через активный аккаунт Azure CLI (`az`).
settings-cloud-azure-signed-in-secret = Аутентификация через сохранённый client secret Service Principal.
settings-cloud-azure-signed-in-environment = Аутентификация через HERDR_AZURE_CLIENT_SECRET.
settings-cloud-azure-credential-missing = Подписка настроена. Добавьте client secret или войдите через `az` CLI, чтобы подключиться.

## Новая VM и новая песочница.

settings-cloud-azure-new-vm = Новая VM
settings-cloud-azure-create-vm = Создать VM
settings-cloud-azure-creating-vm = Создание VM Azure { $name }. Ход выполнения виден в выборе устройства.
settings-cloud-azure-no-window-vm = Откройте главное окно Sheprd, чтобы создать VM.
settings-cloud-azure-new-sandbox = Новая песочница
settings-cloud-azure-create-sandbox = Создать песочницу
settings-cloud-azure-creating-sandbox = Создание песочницы Azure { $name }. Ход выполнения виден в выборе устройства.
settings-cloud-azure-no-window-sandbox = Откройте главное окно Sheprd, чтобы создать песочницу.
settings-cloud-azure-vm-sizes-note = Новые VM хранят диск ОС на локальном хранилище VM, поэтому за диск платить не нужно, а автоостановка удаляет простаивающую VM: храните работу в Git. Они запускаются как Spot там, где Azure предлагает это подписке, и Azure может удалить Spot VM, когда ему снова понадобится ёмкость; иначе оплата идёт по обычной цене. Прейскурант Linux в { $location }, в долларах США, на текущий момент: цены Spot меняются.
settings-cloud-azure-sizes-unknown = Характеристики и цены появятся после сохранения аккаунта и успешного подключения.
settings-cloud-azure-size-no-local-disk = Нет локального хранилища: диск Standard SSD оплачивается до удаления
settings-cloud-azure-size-not-offered = Недоступно в { $location }
# Почасовые и месячные цены по прейскуранту Azure.
settings-cloud-azure-price-spot-regular = Spot { $spot } · обычная { $regular }
settings-cloud-azure-price-spot = Spot { $spot }
settings-cloud-azure-price-regular = Обычная { $regular }
settings-cloud-azure-size-other = Другой
settings-cloud-azure-size-other-detail = Любой размер, доступный в регионе
settings-cloud-azure-size-use = Использовать размер
settings-cloud-azure-sandbox-sizes-note = Оплата посекундно по тарифам Container Apps в { $location } во время работы; приостановленная песочница не оплачивается за CPU и память.
settings-cloud-azure-sandbox-sizes-unknown = Память — 2 ГиБ, диск — 20 ГиБ на vCPU.
# $size — vCPU и память размера, $disk — его диск в ГиБ, $price — стоимость в час.
settings-cloud-azure-sandbox-size = { $size } · диск { $disk } ГиБ
settings-cloud-azure-sandbox-price = { $size } · диск { $disk } ГиБ · { $price } во время работы
settings-cloud-azure-vcpu = { $cores } vCPU

## Устройства Azure.

settings-cloud-azure-devices = Устройства Azure
settings-cloud-azure-remove-note = Удаление устройства удаляет его в Azure вместе с диском и IP. «Удалить только из Sheprd», доступное рядом, оставляет его в Azure, и оплата продолжается.
settings-cloud-azure-device = { $kind ->
        [vm] VM в { $group }
       *[sandbox] песочница в { $group }
    }
settings-cloud-azure-device-size = { $kind ->
        [vm] VM · { $size } в { $group }
       *[sandbox] песочница · { $size } в { $group }
    }
settings-cloud-azure-delete = { $kind ->
        [vm] Удалить VM
       *[sandbox] Удалить песочницу
    }
settings-cloud-azure-delete-vm-warning = «Удалить» удаляет VM { $name } вместе с диском, публичным IP и сетью в Azure, а также здесь. Файлы не сохраняются, и это действие нельзя отменить. «Удалить только из Sheprd» оставляет её в Azure, и оплата продолжается.
settings-cloud-azure-delete-sandbox-warning = «Удалить» удаляет песочницу { $name } в Azure, а также здесь. Файлы не сохраняются, и это действие нельзя отменить. «Удалить только из Sheprd» оставляет её в Azure, и оплата продолжается.
settings-cloud-azure-destroy-contacting = Подключение к Azure…
settings-cloud-azure-destroy-vm = Удаление VM и её диска…
settings-cloud-azure-destroy-leftovers = Удаление её сети и IP…
settings-cloud-azure-destroy-sandbox = Удаление песочницы…
