<script setup lang="ts">
/**
 * 数据分析(WO-141 令⑭:正名,词面键沿用 `mailHub.domainDistTitle`;
 * UNQUADQUADIUM 令⑥:扇形图 + 内嵌图例承载逐扇数据)。
 *
 * 图与四相位在 `MailDomainPie`(分析页「分布」三扇共用);本件只负责卡壳与卡题。
 */
import { t } from '@/locales'
import MailDomainPie from '@/components/app/MailDomainPie.vue'
import { Card, CardContent, CardHeader, CardTitle } from '@/components/ui/card'

const props = defineProps<{
  /** 卡题(缺省 = 数据分析) */
  title?: string
}>()
</script>

<template>
  <Card>
    <CardHeader>
      <CardTitle>{{ props.title ?? t('mailHub.domainDistTitle') }}</CardTitle>
    </CardHeader>
    <CardContent>
      <MailDomainPie show-total />
    </CardContent>
  </Card>
</template>
