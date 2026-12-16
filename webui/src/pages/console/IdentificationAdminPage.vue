<script setup lang="ts">
/**
 * 识别管理宿主（BROMINE_V1 D7 → IODINE_V1 D5；第八十三次业主令④）。
 *
 * 令④：「客户端识别与模型厂商识别除数据外完全一致」—— 合并从路由/Tab 层
 * 下沉到**实现层**：两 Tab 共用 `IdentificationPanel`，差异只经
 * `lib/identification.ts` 的 adapter（数据字段/模式语法/图标槽/文案）。
 *
 * **UNTRISEPTIUM_V1 令④（第一百三十五次业主令）**:新增第三 Tab「邮箱识别」——
 * 用户邮箱域名归类(与邮件中心同数据单源 E390)。
 * **UNQUADUNIUM_V1 令④（第一百三十九次业主令）改判**:邮箱识别与客户端/厂商
 * **同构** —— 同一 `IdentificationPanel` + email adapter(规则匹配;域名清单 = 数据,
 * 不再硬编码闭集)。旧只读列表卡退役。
 *
 * 深链镜像 `?view=client|vendor|email` 保留;旧路径 redirect 不动。
 */
import { PageHeader } from '@/lib/components'
import { IdentificationPanel } from '@/lib/components'
import { Tabs, TabsContent, TabsList, TabsTrigger } from '@/components/ui/tabs'
import { t } from '@/locales'
import { useTabView } from '@/composables/useTabView'
import { clientIdentification, emailIdentification, vendorIdentification } from '@/lib/domain/identification'

const VIEWS = ['client', 'vendor', 'email'] as const
const { tab: view } = useTabView(VIEWS, 'client')
</script>

<template>
  <div class="flex flex-col gap-6">
    <PageHeader :title="t('nav.identification')" />

    <Tabs v-model="view">
      <TabsList class="h-auto! flex-wrap gap-1">
        <TabsTrigger class="h-9!" value="client">
          {{ t('nav.clientIdentification') }}
        </TabsTrigger>
        <TabsTrigger class="h-9!" value="vendor">
          {{ t('nav.modelVendorRules') }}
        </TabsTrigger>
        <TabsTrigger class="h-9!" value="email">
          {{ t('nav.emailIdentification') }}
        </TabsTrigger>
      </TabsList>
      <TabsContent value="client">
        <IdentificationPanel :adapter="clientIdentification" />
      </TabsContent>
      <TabsContent value="vendor">
        <IdentificationPanel :adapter="vendorIdentification" />
      </TabsContent>
      <TabsContent value="email">
        <IdentificationPanel :adapter="emailIdentification" />
      </TabsContent>
    </Tabs>
  </div>
</template>
