# Настройки > Удалённое управление: push relay (push.sheprd.org) — единственный
# способ, которым компьютер отправляет push-уведомления на iPhone. Всегда
# «push relay», никогда просто «relay»: host relay, через которые компьютеры
# связываются друг с другом, — это другое, со своими настройками.

settings-push-relay-title = Отправлять push через релей Sheprd
settings-push-relay-description = Live Activities и уведомления на сопряжённом iPhone, отправляемые через push.sheprd.org.
settings-push-relay-note = Получайте Live Activities и уведомления, когда вы не за этим компьютером. Без push relay уведомления в приложении iPhone перестанут приходить; веб-уведомления доходят только до браузерного приложения, установленного и подписанного отдельно.

# Подтверждение перед включением. Должно соответствовать тому, что push relay
# делает на самом деле (docs/apns-relay-plan.md, "Opt-in").
settings-push-relay-ask = Включить push relay?
settings-push-relay-ask-why = Apple принимает push-уведомления для этого приложения только от Sheprd, поэтому они проходят через небольшой сервер, который мы поддерживаем.
settings-push-relay-ask-sees-title = Что видит push relay
settings-push-relay-ask-sees = Push-токен вашего телефона во время отправки push, время и размер каждого push, а также IP-адреса вашего компьютера и телефона.
settings-push-relay-ask-never-title = Что он никогда не видит
settings-push-relay-ask-never = Ваши промпты, чаты, код, имена файлов и вывод терминала. Уведомления и Live Activities зашифрованы так, что прочитать их может только ваш телефон.
settings-push-relay-ask-cannot-title = Что он не может делать
settings-push-relay-ask-cannot = Подключаться к вашему компьютеру, что-либо запускать или отвечать за вас. Токены не сохраняются и не записываются в логи.
settings-push-relay-ask-apple = Apple также видит push-токен, время и размер каждого push.
settings-push-relay-ask-phone = Push начнут приходить, когда приложение на iPhone тоже разрешит push relay — в его «Настройки > Live Activities».
settings-push-relay-ask-confirm = Включить
settings-push-relay-ask-cancel = Отмена

# Как демон удалённого управления сейчас отправляет push на iPhone.
settings-push-relay-delivery = Доставка push
settings-push-relay-delivery-off = Выкл.: push relay выключен.
settings-push-relay-delivery-push-relay = Через push relay.
settings-push-relay-delivery-other = Демон отправляет push способом, который этот Sheprd не распознаёт; перезапустите удалённое управление или обновите Sheprd.
settings-push-relay-delivery-unknown = Показывается, пока удалённое управление работает.

# Доставка push для каждого связанного хоста, запрошенная по SSH. $host —
# имя хоста; $mode — как его демон отправляет push.
settings-push-relay-hosts = Связанные хосты:
settings-push-relay-host = { $mode ->
    [off] { $host }: выкл., push relay там выключен.
    [push_relay] { $host }: через push relay.
   *[other] { $host }: способ, который этот Sheprd не распознаёт.
}
settings-push-relay-host-unknown = { $host }: там не ответил ни один демон удалённого управления.
settings-push-relay-host-failed = { $host }: не удалось запросить.

# Как прошёл последний push каждого типа. $ago — как давно, например
# «5 мин назад»; $status — код состояния HTTP, например 403.
settings-push-relay-last-alert = { $outcome ->
    [delivered] Последнее уведомление доставлено { $ago }.
    [gone] Последнее уведомление { $ago }: регистрация телефона истекла; она восстановится, когда приложение откроется.
    [limited] Последнее уведомление { $ago }: задержано, слишком много push для этого телефона.
    [refused] Последнее уведомление { $ago }: отклонено ({ $status }).
    [unreachable] Последнее уведомление { $ago }: не удалось связаться с push relay.
    [unsent] Последнее уведомление { $ago }: не отправлено, так как его не удалось запечатать.
   *[other] Последнее уведомление { $ago }: результат, который этот Sheprd не распознаёт.
}
settings-push-relay-last-alert-none = С момента запуска демона уведомлений не было.
settings-push-relay-last-live = { $outcome ->
    [delivered] Последний push Live Activity доставлен { $ago }.
    [gone] Последний push Live Activity { $ago }: регистрация телефона истекла; она восстановится, когда приложение откроется.
    [limited] Последний push Live Activity { $ago }: задержан, слишком много push для этого телефона.
    [refused] Последний push Live Activity { $ago }: отклонён ({ $status }).
    [unreachable] Последний push Live Activity { $ago }: не удалось связаться с push relay.
    [unsent] Последний push Live Activity { $ago }: не отправлен, так как его не удалось запечатать.
   *[other] Последний push Live Activity { $ago }: результат, который этот Sheprd не распознаёт.
}
settings-push-relay-last-live-none = С момента запуска демона push-уведомлений Live Activity не было.

# Отправить тестовый push: демон отправляет каждому сопряжённому iPhone одно тестовое уведомление.
# $device — имя телефона при сопряжении; $status — код состояния HTTP, например 403;
# $error — почему не удалось запросить демон.
settings-push-relay-test = Отправить тестовый push
settings-push-relay-test-sending = Отправка тестового push…
settings-push-relay-test-off = Тестовый push не отправлен: у демона push relay выключен. Перезапустите удалённое управление, если вы только что его включили.
settings-push-relay-test-none = Тестовый push не отправлен: ни один сопряжённый iPhone не зарегистрирован для уведомлений. Откройте приложение Sheprd на телефоне и разрешите уведомления.
settings-push-relay-test-failed = Не удалось отправить тестовый push: { $error }
settings-push-relay-test-old-daemon = демон удалённого управления старше этого Sheprd. Перезапустите удалённое управление и попробуйте снова.
settings-push-relay-test-result = { $outcome ->
    [delivered] { $device }: Apple принял push; он должен появиться на телефоне сейчас.
    [gone] { $device }: регистрация телефона истекла; она восстановится, когда приложение откроется.
    [limited] { $device }: задержан, слишком много push для этого телефона.
    [refused] { $device }: отклонён ({ $status }).
    [unreachable] { $device }: не удалось связаться с push relay.
    [unsent] { $device }: не отправлен, так как его не удалось запечатать.
   *[other] { $device }: результат, который этот Sheprd не распознаёт.
}
