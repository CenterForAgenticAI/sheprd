# Подтверждение перед удалением сохранённых облачных устройств, которые
# назвала команда. $provider — облачный провайдер, например Azure; $machine —
# как он называет одну машину, например VM или workspace; $leftovers — что ещё
# провайдер удалит вместе с ней, его словами.

cloud-destroy-failed = Не удалось удалить { $failed } из { $total ->
        [one] { $total } облачного устройства
        [few] { $total } облачных устройств
       *[other] { $total } облачных устройств
    }. { $device }: { $error }
cloud-destroy-unknown-error = неизвестная ошибка
cloud-destroy-title = { $count ->
        [one] Удалить { $count } устройство?
        [few] Удалить { $count } устройства?
       *[other] Удалить { $count } устройств?
    }
cloud-destroy-note = Это запросила команда. Их файлы не сохраняются, и действие нельзя отменить.
cloud-destroy-cancel = Отмена
cloud-destroy-submit = { $count ->
        [one] Удалить { $count } устройство
        [few] Удалить { $count } устройства
       *[other] Удалить { $count } устройств
    }
cloud-destroy-delete = Удалить { $machine } в { $provider }{ $leftovers } и убрать её из Sheprd
cloud-destroy-forget = Убрать только из Sheprd; { $provider } не может удалить её { $machine } отсюда
