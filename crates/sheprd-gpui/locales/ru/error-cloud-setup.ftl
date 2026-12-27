# Сценарий настройки, который выполняет новая облачная машина. [cloud] —
# таблица конфига, agents и setup — её ключи.

# $device — имя облачного устройства.
error-cloud-setup-no-device = В этом окне нет облачного устройства { $device }
# $provider — имя облачного провайдера.
error-cloud-setup-no-script = Для устройств { $provider } не настроен сценарий настройки; задайте [cloud] agents или setup
error-cloud-setup-script-nul = Сценарий настройки облачного устройства содержит байт NUL
# $limit — размер в байтах.
error-cloud-setup-script-too-long = Сценарий настройки облачного устройства длиннее { $limit } байт
