### Настройки > Fleet: ваши компьютеры и телефоны, хосты, которыми они делятся,
### и кто к чему может обращаться.

settings-fleet-section = Парк устройств
settings-fleet-lead = Объединяет все ваши компьютеры и телефоны, поэтому хост, добавленный на одном, доступен с любого другого. Удалённое управление сопрягает один телефон с этим компьютером; fleet связывает все ваши устройства и требует включённого удалённого управления.

settings-fleet-needs-remote = Fleet требует удалённого управления
settings-fleet-needs-remote-off = Удалённое управление выключено. Его служба на этом компьютере хранит и подписывает fleet, поэтому включите его, чтобы создать fleet или присоединиться к нему.
settings-fleet-needs-remote-down = Удалённое управление включено, но его служба не отвечает: { $error }
settings-fleet-needs-remote-open = Открыть удалённое управление
settings-fleet-needs-remote-restart = Перезапустить

settings-fleet-none = Не в fleet
settings-fleet-none-description = Создайте fleet, чтобы делиться хостами между своими компьютерами и телефонами. Компьютеры присоединяются к нему с этой страницы, когда этот Sheprd может подключиться к ним по SSH.
settings-fleet-none-failed = Не удалось прочитать fleet: { $error }
settings-fleet-reading = Чтение fleet…
settings-fleet-create = Создать fleet
settings-fleet-failed = Fleet не выполнил это действие

settings-fleet-members = Участники
settings-fleet-hosts = Хосты
settings-fleet-machines = Подключённые машины

settings-fleet-kind-computer = Компьютер
settings-fleet-kind-phone = Телефон
settings-fleet-admitted-by = допущен(а) участником { $member }
settings-fleet-founder = основал(а) fleet
settings-fleet-this-computer = этот компьютер

settings-fleet-remove = Удалить
settings-fleet-leave = Покинуть
settings-fleet-cancel = Отмена
settings-fleet-remove-why = Почему? Скомпрометированное устройство забирает с собой всё, что добавило.
settings-fleet-reason-lost = Потеряно
settings-fleet-reason-compromised = Скомпрометировано
settings-fleet-reason-retired = Выведено из эксплуатации
settings-fleet-remove-only = Удалено везде; то, что оно добавило, остаётся.
settings-fleet-remove-with = Удалено везде вместе с тем, что оно добавило: { $members ->
    [one] { $members } участник
   *[other] участников: { $members }
} и { $hosts ->
    [one] { $hosts } хост
   *[other] хостов: { $hosts }
}.

settings-fleet-host-line = Добавил(а) { $member } · { $allowed ->
    [0] нет разрешённых компьютеров
    [one] разрешён { $allowed } компьютер
   *[other] разрешено компьютеров: { $allowed }
}
settings-fleet-host-held = Два участника добавили его с разными ключами: откройте его с компьютера, который может их проверить.
settings-fleet-host-member = Разрешить { $member }
settings-fleet-host-access = Доступ
settings-fleet-host-access-hide = Скрыть доступ
settings-fleet-host-version = Sheprd { $version }
settings-fleet-host-up-to-date = актуален
settings-fleet-host-update-available = доступно обновление
settings-fleet-host-update-to = доступно обновление ({ $latest })
settings-fleet-host-updating = обновление…
settings-fleet-host-update-failed = обновление не удалось
settings-fleet-remove-host = Удалить везде
settings-fleet-remove-host-ask = Каждый компьютер потеряет доступ к этому хосту.

settings-fleet-suspended = { $member } отключён(а)
settings-fleet-suspended-description = Удаление этого участника пришло раньше его истории; он остаётся отключённым, пока история не прояснит ситуацию.
settings-fleet-equivocating = { $member } подписал(а) в двух местах
settings-fleet-equivocating-description = Его ключ используется на двух устройствах: клонированный диск, восстановленная резервная копия или кража. То, что он добавляет, не учитывается, пока вы его не удалите.

settings-fleet-machines-none = Другие машины не найдены
settings-fleet-machines-none-description = Здесь показываются устройства, к которым это окно подключено по SSH, чтобы пригласить их в fleet или добавить как хост.
settings-fleet-machine-member = В вашем fleet
settings-fleet-machine-outside = Не в вашем fleet
settings-fleet-machine-elsewhere = В другом fleet
settings-fleet-machine-failed = Не удалось запросить
settings-fleet-machine-removed = Удалён из вашего fleet
settings-fleet-machine-unknown = Проверка…
settings-fleet-machine-working = Выполняется…
settings-fleet-restart-daemon = Перезапустить
settings-fleet-restart-daemon-label = Перезапустить демон на { $machine }
settings-fleet-restart-all = Перезапустить все демоны
settings-fleet-restart-all-description = Перезапускает демон удалённого управления или relay agent на каждой доступной машине в этом списке. Терминалы и агенты продолжают работать.
settings-fleet-restart-all-button = Перезапустить все
settings-fleet-invite = Пригласить
settings-fleet-invite-ask = Пригласить этот компьютер? Он сможет открывать терминалы на ваших хостах, а ваши компьютеры — на нём.
settings-fleet-share = Поделиться
settings-fleet-share-ask = Поделиться этим хостом с компьютерами, которым разрешено ниже:
settings-fleet-machine-agent = Обычный хост в вашем fleet
settings-fleet-machine-no-daemon = Здесь нет Sheprd; его можно добавить как обычный хост
settings-fleet-machine-unchecked = Его SSH-ключ не проверен, поэтому fleet не может им поделиться
settings-fleet-share-plain = Поделиться как обычным хостом
settings-fleet-share-plain-ask = Установит sheprd-relay-agent на эту машину, запустит его как пользовательскую службу на relay этого компьютера и даст доступ по SSH компьютерам, разрешённым ниже:

settings-fleet-removed = Этот компьютер больше не в fleet
settings-fleet-hosted = Этот компьютер — общий хост fleet
settings-fleet-hosted-description = Fleet позволяет разрешённым здесь компьютерам открывать на нём терминалы. Это не участник, поэтому он ничего не подписывает; удалить его из fleet может участник.
settings-fleet-removed-description = Участник удалил его. Его ключи больше нигде не учитываются; забудьте fleet здесь, чтобы удалить то, что он записал, затем присоединитесь снова с новым подтверждением.
settings-fleet-forget = Забыть fleet
settings-fleet-scrub = Удалить доступ fleet
settings-fleet-scrub-ask = Удалить все способы, которыми fleet получает доступ к этой учётной записи: его строки authorized_keys и записи relay agent. Ничего не подписывается; это только убирает доступ.
settings-fleet-scrub-description = Последнее средство для машины, до которой не может добраться ни один участник: удаляет всё, что любой fleet записал на неё.
settings-fleet-unsaved = { $count ->
    [one] Не удалось добавить в «Устройства» { $count } хост fleet
    [few] Не удалось добавить в «Устройства» { $count } хоста fleet
   *[other] Не удалось добавить в «Устройства» { $count } хостов fleet
}

settings-fleet-join-card = У { $machine } уже есть fleet
settings-fleet-join-card-description = { $members ->
    [one] { $members } участник
   *[other] Участников: { $members }
} и { $hosts ->
    [0] нет хостов
    [one] { $hosts } хост
   *[other] хостов: { $hosts }
}. Присоединение позволит им обращаться к этому компьютеру, а этому компьютеру — к ним. { $machine } допустит его сразу: этот Sheprd подключается к нему по SSH.
settings-fleet-join-card-join = Присоединиться к fleet { $machine }
settings-fleet-join-card-through = Через { $machine }
settings-fleet-join-card-create = Создать свой

settings-fleet-invite-card = { $count ->
    [1] Компьютер, до которого вы можете добраться, не в вашем fleet
   *[other] Компьютеров, до которых вы можете добраться, нет в вашем fleet: { $count }
}
settings-fleet-invite-card-description = { $machines }. Приглашение { $count ->
    [1] позволит каждому участнику открывать на нём терминалы, а ему — на ваших.
   *[other] позволит каждому участнику открывать на них терминалы, а им — на ваших.
}
settings-fleet-invite-card-invite = { $count ->
    [1] Пригласить его
   *[other] Пригласить все: { $count }
}
settings-fleet-invite-card-later = Не сейчас

settings-fleet-share-plain-card = { $count ->
    [1] Обычный SSH-хост, до которого вы можете добраться, не в вашем fleet
   *[other] Обычных SSH-хостов, до которых вы можете добраться, нет в вашем fleet: { $count }
}
settings-fleet-share-plain-card-description = { $machines }. Общий доступ установит sheprd-relay-agent на { $count ->
    [1] нём
   *[other] них
} как пользовательскую службу на relay этого компьютера, чтобы ваш fleet мог подключаться к { $count ->
    [1] нему
   *[other] ним
} по SSH.
settings-fleet-share-plain-card-share = { $count ->
    [1] Поделиться им
   *[other] Поделиться всеми: { $count }
}

settings-fleet-joins = Ожидают присоединения
settings-fleet-join-line = Телефон · запрос через { $device }
settings-fleet-join-ask = Допустить этот телефон? Он сможет обращаться к каждому хосту Sheprd в fleet и подтверждать присоединение компьютеров.
settings-fleet-admit = Допустить

settings-fleet-update-card-title = { $count ->
    [1] В вашем fleet доступно обновление Sheprd
   *[other] Обновления Sheprd доступны на { $count } компьютерах fleet
}
settings-fleet-update-card-description = { $machines }. Каждый загрузит подписанный релиз, установит его и перезапустится (этот компьютер — последним). Терминалы и агенты продолжат работать.
settings-fleet-update-running-title = { $count ->
    [one] Обновление Sheprd на { $count } компьютере fleet
    [few] Обновление Sheprd на { $count } компьютерах fleet
   *[other] Обновление Sheprd на { $count } компьютерах fleet
}
settings-fleet-update-running-description = Каждый компьютер загружает и устанавливает релиз, затем перезапускается. Терминалы и агенты продолжают работать.
settings-fleet-update-failed-title = { $count ->
    [1] Обновление Sheprd в fleet не завершилось
   *[other] Обновления Sheprd в fleet не завершились: { $count }
}
settings-fleet-update-working = Обновление…
settings-fleet-update-confirm = { $count ->
    [one] Обновить { $count } компьютер
    [few] Обновить все { $count } компьютера
   *[other] Обновить все { $count } компьютеров
}
settings-fleet-update-row-title = Обновить Sheprd во всём fleet
settings-fleet-update-row-description = { $count ->
    [one] Проверить и обновить { $count } доступный компьютер fleet за один шаг.
    [few] Проверить и обновить { $count } доступных компьютера fleet за один шаг.
   *[other] Проверить и обновить { $count } доступных компьютеров fleet за один шаг.
}
settings-fleet-update-row-ask = Проверить и обновить { $machines }? Каждый загрузит подписанный релиз, установит его и перезапустится (этот компьютер — последним). Терминалы и агенты продолжат работать.
settings-fleet-update-row-none = Сейчас ни один компьютер fleet нельзя обновить.
settings-fleet-update-button = Обновить все…

settings-fleet-homed-notice = Агент ретрансляции останавливается при выходе из системы
settings-fleet-homed-notice-detail = { $count ->
    [1] У аккаунта на { $hosts } домашний каталог systemd-homed: он остаётся зашифрованным, пока этот человек не войдёт в систему, поэтому linger не включается (systemd/systemd#34151), а агент ретрансляции работает только пока этот человек в системе.
   *[other] У { $count } аккаунтов на { $hosts } домашние каталоги systemd-homed: они остаются зашифрованными, пока эти люди не войдут в систему, поэтому linger не включается (systemd/systemd#34151), а агенты ретрансляции работают только пока эти люди в системе.
}
settings-fleet-stuck-title = { $count ->
    [1] Компьютер перестал синхронизировать парк
    [one] { $count } компьютер перестал синхронизировать парк
    [few] { $count } компьютера перестали синхронизировать парк
   *[other] { $count } компьютеров перестали синхронизировать парк
}
settings-fleet-stuck-full-here = Журнал парка на этом компьютере заполнен.
settings-fleet-stuck-full = Журнал парка на { $machine } заполнен.
settings-fleet-stuck-behind = { $machine } не получает изменения парка уже { $duration }.
settings-fleet-stuck-split-here = Парк разделился: этот компьютер и другие обрезали свои журналы парка по отдельности, и каждый отвергает изменения другого.
settings-fleet-stuck-split-description = Компьютеры на другой стороне могут отклонять подключения с этого, а изменения доступа и удаления там не доходят сюда. Запустите «sheprd fleet status» на каждом компьютере, чтобы увидеть, какие журналы расходятся.
settings-fleet-stuck-waiting-here = { $count ->
    [1] На этом компьютере 1 изменение парка ждёт
    [one] На этом компьютере { $count } изменение парка ждёт
    [few] На этом компьютере { $count } изменения парка ждут
   *[other] На этом компьютере { $count } изменений парка ждут
} более ранних изменений, которые так и не пришли.
settings-fleet-stuck-description = Пока они не догонят, они не видят новые компьютеры и отвергают их подключения. Перезапуск фонового сервиса загрузит текущую сборку и обрежет заполненный журнал; терминалы и агенты продолжат работать.
settings-fleet-stuck-restart = { $count ->
    [1] Перезапустить
    [2] Перезапустить оба
   *[other] Перезапустить все { $count }
}
settings-fleet-stuck-minutes = { $count ->
    [1] минуту
    [one] { $count } минуту
    [few] { $count } минуты
   *[other] { $count } минут
}
settings-fleet-stuck-hours = { $count ->
    [1] час
    [one] { $count } час
    [few] { $count } часа
   *[other] { $count } часов
}
settings-fleet-stuck-days = { $count ->
    [1] день
    [one] { $count } день
    [few] { $count } дня
   *[other] { $count } дней
}
