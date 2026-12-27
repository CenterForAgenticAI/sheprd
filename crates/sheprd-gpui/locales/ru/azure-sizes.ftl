# Размеры виртуальных машин и песочниц Azure в Настройки > Облачные устройства. vCPU — число виртуальных процессоров; GiB — двоичные гигабайты. Названия размеров, например Standard_D2pds_v6, берутся из Azure и остаются как есть.

# $gib — размер памяти в GiB, с одним десятичным знаком, если он не целый.
azure-sizes-gib = { $gib } GiB
# Спецификация размера виртуальной машины: $memory — сообщение azure-sizes-gib, $arch — azure-sizes-arch.
azure-sizes-vm = { $cores } vCPU · { $memory } · { $arch }
# Архитектура процессора.
azure-sizes-arch = { $arch ->
        [arm] Arm
       *[x64] x64
    }
# Размер песочницы: $cores может быть дробью, например 0.5.
azure-sizes-sandbox = { $cores } vCPU · { $memory }
# Цена по тарифу в долларах США; $amount уже с десятичными знаками.
azure-sizes-hourly = ${ $amount }/ч
# $monthly — цена за 730 часов работы, в целых долларах.
azure-sizes-hourly-monthly = ${ $amount }/ч · ~${ $monthly }/мес
# Размер сохранённой виртуальной машины: $size — имя Azure для него, $spec — сообщение azure-sizes-vm; Spot VM работают на свободных мощностях по сниженной цене.
azure-sizes-device-vm = { $size } · { $spec } · { $spot ->
        [yes] Spot
       *[no] обычная цена
    }
# Сохранённая виртуальная машина, размер которой регион не перечисляет.
azure-sizes-device-vm-unlisted = { $size } · { $spot ->
        [yes] Spot
       *[no] обычная цена
    }
