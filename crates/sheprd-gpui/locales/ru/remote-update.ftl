# Обновление Sheprd на другой машине (устройство SSH или облачное) из этого
# приложения: значок в заголовке боковой панели устройства и подтверждение,
# которое он открывает. $host — имя устройства в боковой панели; $current и $latest —
# версии релиза, например 20261109.1.

# Значок, когда Sheprd на машине предлагает более новый релиз.
remote-update-pill = Обновить
# Значок, пока машина загружает, устанавливает и перезапускается.
remote-update-pill-updating = Обновление…
# Значок, когда обновление не завершилось.
remote-update-pill-failed = Ошибка обновления
remote-update-pill-tooltip = { $host }: доступен Sheprd { $latest }. Нажмите, чтобы обновить его там.
remote-update-pill-tooltip-newer = { $host }: доступен более новый Sheprd. Нажмите, чтобы обновить его там.
remote-update-pill-tooltip-updating = { $host } обновляет Sheprd
remote-update-pill-tooltip-failed = { $host } не удалось обновить Sheprd. Нажмите для подробностей.

remote-update-title = Обновить Sheprd на { $host }?
remote-update-versions = На { $host } работает Sheprd { $current }. Доступен Sheprd { $latest }.
remote-update-latest = На { $host } доступен Sheprd { $latest }.
remote-update-newer = На { $host } доступен более новый Sheprd.
remote-update-note = Sheprd там загрузит подписанный релиз, установит его и перезапустится. Терминалы и агенты продолжат работать.
remote-update-confirm = Обновить
remote-update-retry = Попробовать снова
remote-update-cancel = Отмена
remote-update-close = Закрыть
remote-update-updating-title = Обновление Sheprd на { $host }
remote-update-updating-body = Sheprd там загружает и устанавливает релиз, затем перезапускается. Это может занять несколько минут.
remote-update-failed-title = Не удалось обновить Sheprd на { $host }
remote-update-current-title = Sheprd на { $host } уже актуален
remote-update-current-body = Сейчас для него нет более нового релиза.

# Обновление всех Sheprd во флоте или на всех подключённых машинах одним подтверждением.
remote-update-switch-all = Обновить все ({ $count })…
remote-update-fleet-title = Обновить Sheprd во всём вашем флоте?
remote-update-all-title = Обновить Sheprd везде?
remote-update-fleet-none-title = Сейчас ни один Sheprd в вашем флоте нельзя обновить
remote-update-all-none-title = Сейчас ни один Sheprd нельзя обновить
remote-update-none-body = Подключите компьютеры, которые хотите обновить, или дождитесь завершения уже запущенных обновлений.
remote-update-item-versions = { $current } → { $latest }
remote-update-item-latest = → { $latest }
remote-update-item-offered = Доступно обновление
remote-update-item-check = Проверить и обновить, если есть новая версия
remote-update-item-check-version = { $current } · проверить обновления
remote-update-item-this-computer = этот компьютер · обновляется последним
remote-update-item-this-computer-only = этот компьютер
remote-update-skipped-heading = Пропущено
remote-update-all-note = Каждая машина загрузит подписанный релиз, установит его и перезапустится. Терминалы и агенты продолжат работать.
remote-update-all-confirm = { $count ->
    [one] Обновить { $count } компьютер
    [few] Обновить все { $count } компьютера
   *[other] Обновить все { $count } компьютеров
}
