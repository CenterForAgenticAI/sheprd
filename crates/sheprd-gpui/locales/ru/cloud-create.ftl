# Подтверждение перед созданием облачных машин, которые запросила команда.
# $provider — облачный провайдер, например Coder; $kind — как он называет одну
# машину по-английски: machine, sandbox, workspace, container, VM или sprite.

cloud-create-title = { $count ->
        [one] Создать { $count } { $provider } { $kind }?
        [few] Создать { $count } { $provider } { $kind ->
            [machine] машины
            [sandbox] песочницы
            [workspace] рабочих пространства
            [container] контейнера
            [VM] виртуальные машины
            [sprite] спрайта
           *[other] { $kind }
        }?
       *[other] Создать { $count } { $provider } { $kind ->
            [machine] машин
            [sandbox] песочниц
            [workspace] рабочих пространств
            [container] контейнеров
            [VM] виртуальных машин
            [sprite] спрайтов
           *[other] { $kind }
        }?
    }
# Шаблон и пресет рабочего пространства Coder, каждый назван или по умолчанию.
cloud-create-template-preset = Из шаблона { $template }, с пресетом { $preset }.
cloud-create-template-default-preset = Из шаблона { $template }, с его пресетом по умолчанию.
cloud-create-only-template-preset = Из единственного шаблона развёртывания, с пресетом { $preset }.
cloud-create-only-template-default-preset = Из единственного шаблона развёртывания, с его пресетом по умолчанию.
cloud-create-install = Herdr устанавливается на каждую машину, где его нет.
cloud-create-no-install = Herdr не устанавливается; машина без него завершится ошибкой.
cloud-create-setup = Перед готовностью на каждой выполнится скрипт настройки из [cloud].
cloud-create-no-setup = Скрипт настройки не выполняется.
cloud-create-cost = Это запросила команда. { $provider } тарифицирует каждую машину, пока её не удалят.
cloud-create-cancel = Отмена
cloud-create-submit = Создать { $count }
# Уведомление после завершения пакетного создания.
cloud-create-done-title = Облачные устройства созданы
cloud-create-done = { $total ->
        [one] { $ready } из { $total } нового облачного устройства готово. Выберите его в списке устройств.
        [few] { $ready } из { $total } новых облачных устройств готовы. Выберите нужное в списке устройств.
       *[other] { $ready } из { $total } новых облачных устройств готовы. Выберите нужное в списке устройств.
    }
# $device — имя первого устройства с ошибкой.
cloud-create-done-failed = { $total ->
        [one] { $ready } из { $total } нового облачного устройства готово. Выберите его в списке устройств. Не удалось: { $failed }. { $device }: { $error }
        [few] { $ready } из { $total } новых облачных устройств готовы. Выберите нужное в списке устройств. Не удалось: { $failed }. { $device }: { $error }
       *[other] { $ready } из { $total } новых облачных устройств готовы. Выберите нужное в списке устройств. Не удалось: { $failed }. { $device }: { $error }
    }
cloud-create-unknown-error = неизвестная ошибка
