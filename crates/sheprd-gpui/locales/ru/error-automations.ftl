# Сбои чтения или запуска sheprd-automate, программы автоматизации, на хосте.
# $host — имя хоста; $path — путь сценария автоматизации на нём.

error-automations-approved = { $path } уже одобрен на { $host }
error-automations-failed = sheprd-automate: команда завершилась неудачей
error-automations-json = sheprd-automate вывела данные, которые это приложение не может прочитать
error-automations-missing = sheprd-automate не установлен на этом хосте
# $platform — система и процессор, например linux-x86_64.
error-automations-no-build = У этого приложения нет сборки sheprd-automate для { $platform }
error-automations-no-script = На { $host } нет сценария автоматизации { $path }
error-automations-not-read = { $host } ещё не прочитан; повторите через мгновение
error-automations-off = Автоматизации отключены в Sheprd: Настройки, Боковая панель, Показывать автоматизации
# $found и $expected — номера версий протокола отчётов.
error-automations-protocol = sheprd-automate на этом хосте говорит протоколом отчётов { $found }; это приложение читает { $expected }. Обновите это приложение.
# $error — собственное сообщение sheprd-automate, сохранённое как есть.
error-automations-refused = sheprd-automate: { $error }
error-automations-run = Не удалось запустить sheprd-automate: { $error }
error-automations-runs-active = На этом хосте выполняются автоматизации; обновите после их завершения
error-automations-unknown-host = Нет подключённого хоста с именем { $host }
error-automations-unknown-version = Не удалось прочитать версию поставляемого sheprd-automate, поэтому его нельзя установить
error-automations-unsupported-host = Автоматизации не могут достичь хоста такого типа
# $output — что вывела команда `sheprd-automate --version`, сохранено как есть.
error-automations-version = sheprd-automate: неожиданный вывод версии: { $output }
