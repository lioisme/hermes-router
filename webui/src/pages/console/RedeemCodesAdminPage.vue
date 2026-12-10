<script setup lang="ts">
/**
 * WO-153 令③/④(业主:收款是支付治理领域,和兑换码并非一个领域):
 * 兑换码 = **独立一级条目**(台账 + 获取入口),不再与支付参数同住「商贸」页。
 *
 * 域边界(与支付治理页的分工):
 *  * 本页 = 平台**面额凭证**的签发与核销台账(备付资金、获取地址、使用记录);
 *  * `/console/payments` = 外部**收款**通路(通道/充值单/回调尝试/提现/支付参数)。
 * 两者共用的只有钱包入账原语:流水类型已经分域(`topup` vs `redeem`),故界面上
 * 也不应互相借宿主 —— 旧「商贸」这个模糊域名词随本页退役。
 */
import { useTabView } from '@/composables/useTabView'
import { PageHeader, RedeemCodesPanel, RedeemLinkCard } from '@/lib/components'
import { t } from '@/locales'
import { Tabs, TabsContent, TabsList, TabsTrigger } from '@/components/ui/tabs'

// Tab 标签与页标题错开词面(同屏双现撞骨架重复文本判据)。
const TABS = ['codes', 'link'] as const
const { tab } = useTabView(TABS, 'codes')
</script>

<template>
  <div class="flex flex-col gap-6">
    <PageHeader :title="t('nav.adminRedeemCodes')" />
    <Tabs v-model="tab">
      <TabsList class="h-auto! flex-wrap gap-1">
        <TabsTrigger value="codes">
          {{ t('adminCommerce.tabCodes') }}
        </TabsTrigger>
        <TabsTrigger value="link">
          {{ t('adminCommerce.tabLink') }}
        </TabsTrigger>
      </TabsList>
      <TabsContent value="codes">
        <RedeemCodesPanel />
      </TabsContent>
      <TabsContent value="link">
        <RedeemLinkCard />
      </TabsContent>
    </Tabs>
  </div>
</template>
