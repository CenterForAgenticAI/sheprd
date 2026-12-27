locks-confirm-unlock-title = { $count ->
    [one] Снять { $count } блокировку файла?
    [few] Снять { $count } блокировки файлов?
   *[other] Снять { $count } блокировок файлов?
}
locks-confirm-unlock-note = Эти пути удерживает другая вкладка. Снятие её блокировки позволит редактировать одновременно и может привести к конфликтующим изменениям.
locks-confirm-unlock-row = { $path } — удерживает { $owner } ({ $provenance })
locks-confirm-unlock-cancel = Отмена
locks-confirm-unlock-confirm = Снять блокировку

locks-badge-holding-aria = Удерживаются блокировки файлов — нажмите, чтобы управлять
locks-badge-waiting-aria = Ожидание блокировки файла — нажмите, чтобы посмотреть
locks-tooltip-holding-header = { $count ->
    [one] Удерживается { $count } блокировка файла:
    [few] Удерживаются { $count } блокировки файлов:
   *[other] Удерживаются { $count } блокировок файлов:
}
locks-tooltip-waiting-header = Ожидание блокировки файла:
locks-tooltip-lock-line = { $path } ({ $provenance }, { $ttl })
locks-tooltip-wait-line = { $paths } — заблокировано: { $blockers }
locks-tooltip-click-hint = Нажмите на значок, чтобы посмотреть или принудительно снять блокировку

locks-inspect-title = Блокировки файлов — { $tab }
locks-inspect-held-heading = Удерживаются этой вкладкой
locks-inspect-waiting-heading = Ожидание блокировок
locks-inspect-blockers-heading = Блокирующие блокировки
locks-inspect-empty = Эта вкладка не удерживает активных блокировок файлов.
locks-inspect-meta = { $provenance } · осталось { $ttl }
locks-inspect-meta-reason = { $provenance } · осталось { $ttl } · { $reason }
locks-inspect-wait-row = Ожидание { $elapsed } для { $paths }
locks-inspect-blocked-by = Удерживает { $owner }
locks-inspect-holder-blocked = Ожидание ввода пользователя
locks-inspect-force-unlock = Снять принудительно
locks-inspect-unlock-all = Снять все
locks-inspect-close = Закрыть
