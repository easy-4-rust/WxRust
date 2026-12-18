//! 小程序服务实现。
//!
//! 对应 Java `cn.binarywang.wx.miniapp.api.impl.WxMaServiceImpl`（继承
//! `WxMaServiceHttpComponentsImpl` → `BaseWxMaServiceImpl`）：组合门面 trait
//! 的默认实现 + 多小程序配置管理（对应 Java `configMap` +
//! `WxMaConfigHolder`）。子服务以 `Weak<dyn WxMaService>` 注入（对应 Java
//! `new WxMaUserServiceImpl(this)` 的循环引用，Rust 用弱引用打破），由
//! Wave 3 一次性装配 53 个子服务（对应 Java Base 构造器中的子服务字段）。

use std::collections::HashMap;
use std::sync::{Arc, Mutex, OnceLock};

use crate::api::r#impl::{
    WxMaAnalysisServiceImpl, WxMaCloudServiceImpl, WxMaCodeServiceImpl, WxMaComplaintServiceImpl,
    WxMaCustomserviceWorkServiceImpl, WxMaDeviceSubscribeServiceImpl,
    WxMaEmployeeRelationServiceImpl, WxMaExpressDeliveryReturnServiceImpl, WxMaExpressServiceImpl,
    WxMaFaceServiceImpl, WxMaImgProcServiceImpl, WxMaImmediateDeliveryServiceImpl,
    WxMaInternetServiceImpl, WxMaIntracityServiceImpl, WxMaJsapiServiceImpl, WxMaKefuServiceImpl,
    WxMaLinkServiceImpl, WxMaLiveGoodsServiceImpl, WxMaLiveMemberServiceImpl, WxMaLiveServiceImpl,
    WxMaMarketingServiceImpl, WxMaMediaServiceImpl, WxMaMsgServiceImpl, WxMaOcrServiceImpl,
    WxMaOpenApiServiceImpl, WxMaOrderManagementServiceImpl, WxMaOrderShippingServiceImpl,
    WxMaPluginServiceImpl, WxMaProductOrderServiceImpl, WxMaProductServiceImpl,
    WxMaPromotionServiceImpl, WxMaQrcodeJumpServiceImpl, WxMaQrcodeServiceImpl,
    WxMaReimburseInvoiceServiceImpl, WxMaRunServiceImpl, WxMaSchemeServiceImpl,
    WxMaSecurityServiceImpl, WxMaSettingServiceImpl, WxMaShareServiceImpl,
    WxMaShopAccountServiceImpl, WxMaShopAfterSaleServiceImpl, WxMaShopAuditServiceImpl,
    WxMaShopCatServiceImpl, WxMaShopCouponServiceImpl, WxMaShopDeliveryServiceImpl,
    WxMaShopImgServiceImpl, WxMaShopOrderServiceImpl, WxMaShopPayServiceImpl,
    WxMaShopRegisterServiceImpl, WxMaShopSharerServiceImpl, WxMaShopSpuServiceImpl,
    WxMaSubscribeServiceImpl, WxMaUserServiceImpl, WxMaVodServiceImpl, WxMaXPayServiceImpl,
};
use crate::api::{
    WxMaAnalysisService, WxMaCloudService, WxMaCodeService, WxMaComplaintService,
    WxMaCustomserviceWorkService, WxMaDeviceSubscribeService, WxMaEmployeeRelationService,
    WxMaExpressDeliveryReturnService, WxMaExpressService, WxMaFaceService,
    WxMaImmediateDeliveryService, WxMaInternetService, WxMaIntracityService, WxMaJsapiService,
    WxMaKefuService, WxMaLinkService, WxMaLiveGoodsService, WxMaLiveMemberService, WxMaLiveService,
    WxMaMarketingService, WxMaMediaService, WxMaMsgService, WxMaOpenApiService,
    WxMaOrderManagementService, WxMaOrderShippingService, WxMaPluginService,
    WxMaProductOrderService, WxMaProductService, WxMaPromotionService, WxMaQrcodeJumpService,
    WxMaQrcodeService, WxMaReimburseInvoiceService, WxMaRunService, WxMaSchemeService,
    WxMaSecurityService, WxMaService, WxMaSettingService, WxMaShareService, WxMaShopAccountService,
    WxMaShopAfterSaleService, WxMaShopAuditService, WxMaShopCatService, WxMaShopCouponService,
    WxMaShopDeliveryService, WxMaShopImgService, WxMaShopOrderService, WxMaShopPayService,
    WxMaShopRegisterService, WxMaShopSharerService, WxMaShopSpuService, WxMaSubscribeService,
    WxMaUserService, WxMaVodService, WxMaXPayService,
};
use crate::config::WxMaConfig;
use crate::util::wx_ma_config_holder;
use wx_rust_common::http::HttpRequestInterceptor;
use wx_rust_common::service::{WxImgProcService, WxOcrService};
use wx_rust_common::util::http::{MediaUploadRequestExecutor, UploadHeaderNames};

/// 子服务集合（对应 Java WxMaService 各 `getXxxService()` 返回的子服务字段）。
struct SubServices {
    user: Arc<dyn WxMaUserService>,
    msg: Arc<dyn WxMaMsgService>,
    media: Arc<dyn WxMaMediaService>,
    kefu: Arc<dyn WxMaKefuService>,
    analysis: Arc<dyn WxMaAnalysisService>,
    code: Arc<dyn WxMaCodeService>,
    express: Arc<dyn WxMaExpressService>,
    security: Arc<dyn WxMaSecurityService>,
    setting: Arc<dyn WxMaSettingService>,
    subscribe: Arc<dyn WxMaSubscribeService>,
    share: Arc<dyn WxMaShareService>,
    scheme: Arc<dyn WxMaSchemeService>,
    link: Arc<dyn WxMaLinkService>,
    qrcode: Arc<dyn WxMaQrcodeService>,
    jsapi: Arc<dyn WxMaJsapiService>,
    plugin: Arc<dyn WxMaPluginService>,
    run: Arc<dyn WxMaRunService>,
    open_api: Arc<dyn WxMaOpenApiService>,
    internet: Arc<dyn WxMaInternetService>,
    shop_account: Arc<dyn WxMaShopAccountService>,
    shop_after_sale: Arc<dyn WxMaShopAfterSaleService>,
    shop_audit: Arc<dyn WxMaShopAuditService>,
    shop_cat: Arc<dyn WxMaShopCatService>,
    shop_coupon: Arc<dyn WxMaShopCouponService>,
    shop_delivery: Arc<dyn WxMaShopDeliveryService>,
    shop_img: Arc<dyn WxMaShopImgService>,
    shop_order: Arc<dyn WxMaShopOrderService>,
    shop_pay: Arc<dyn WxMaShopPayService>,
    shop_register: Arc<dyn WxMaShopRegisterService>,
    shop_sharer: Arc<dyn WxMaShopSharerService>,
    shop_spu: Arc<dyn WxMaShopSpuService>,
    product: Arc<dyn WxMaProductService>,
    product_order: Arc<dyn WxMaProductOrderService>,
    order_management: Arc<dyn WxMaOrderManagementService>,
    order_shipping: Arc<dyn WxMaOrderShippingService>,
    express_delivery_return: Arc<dyn WxMaExpressDeliveryReturnService>,
    immediate_delivery: Arc<dyn WxMaImmediateDeliveryService>,
    employee_relation: Arc<dyn WxMaEmployeeRelationService>,
    customservice_work: Arc<dyn WxMaCustomserviceWorkService>,
    live: Arc<dyn WxMaLiveService>,
    live_goods: Arc<dyn WxMaLiveGoodsService>,
    live_member: Arc<dyn WxMaLiveMemberService>,
    cloud: Arc<dyn WxMaCloudService>,
    vod: Arc<dyn WxMaVodService>,
    xpay: Arc<dyn WxMaXPayService>,
    marketing: Arc<dyn WxMaMarketingService>,
    promotion: Arc<dyn WxMaPromotionService>,
    intracity: Arc<dyn WxMaIntracityService>,
    complaint: Arc<dyn WxMaComplaintService>,
    device_subscribe: Arc<dyn WxMaDeviceSubscribeService>,
    face: Arc<dyn WxMaFaceService>,
    reimburse_invoice: Arc<dyn WxMaReimburseInvoiceService>,
    qrcode_jump: Arc<dyn WxMaQrcodeJumpService>,
    // 对应 Java `WxMaService.getOcrService()/getImgProcService()`：无独立
    // 接口，直接实现 common trait（`WxOcrService`/`WxImgProcService`）
    ocr: Arc<dyn WxOcrService>,
    img_proc: Arc<dyn WxImgProcService>,
}

/// 小程序服务实现。自建客户端的默认上传由 Hyper 发送，其余路径使用 Reqwest。
pub struct WxMaServiceImpl {
    client: reqwest::Client,
    upload_client: Option<OnceLock<reqwest::Client>>,
    sdk_upload: OnceLock<MediaUploadRequestExecutor>,
    upload_header_names: Arc<UploadHeaderNames>,
    request_interceptors: Vec<HttpRequestInterceptor>,
    config_storages: Mutex<HashMap<String, Arc<dyn WxMaConfig>>>,
    default_appid: String,
    sub_services: OnceLock<SubServices>,
}

impl WxMaServiceImpl {
    /// 构建服务（子服务注入 `Weak<dyn WxMaService>` 打破循环引用）。
    ///
    /// # 参数
    /// - `config`：初始小程序配置
    pub fn new_arc(config: Arc<dyn WxMaConfig>) -> Arc<Self> {
        Self::new_arc_with_interceptors(config, Vec::new())
    }

    /// 使用小程序配置和有序拦截器构建服务，保留 SDK 默认上传客户端。
    pub fn new_arc_with_interceptors(
        config: Arc<dyn WxMaConfig>,
        request_interceptors: Vec<HttpRequestInterceptor>,
    ) -> Arc<Self> {
        Self::build(
            config,
            reqwest::Client::new(),
            Some(OnceLock::new()),
            request_interceptors,
            Arc::default(),
        )
    }

    /// 使用自带原生头表按顺序运行拦截器，返回共享小程序服务。
    /// config 为初始配置，request_interceptors 共享同一请求视图。适用于 Git 和路径依赖。
    pub fn new_arc_with_native_interceptors(
        config: Arc<dyn WxMaConfig>,
        request_interceptors: Vec<crate::native::HttpRequestInterceptor>,
    ) -> Arc<Self> {
        if request_interceptors.is_empty() {
            return Self::new_arc(config);
        }
        Self::new_arc_with_interceptors(config, vec![crate::native::adapt(request_interceptors)])
    }

    /// 使用 SDK 默认客户端和拦截器构建服务。header_names 为转换成 HeaderName 前的原始名称。
    /// 只影响默认上传中实际存在的自定义头，重复值依注册顺序匹配。非法名称返回错误。
    pub fn new_arc_with_upload_header_names(
        config: Arc<dyn WxMaConfig>,
        request_interceptors: Vec<HttpRequestInterceptor>,
        header_names: Vec<String>,
    ) -> Result<Arc<Self>, wx_rust_common::error::WxErrorException> {
        let names = UploadHeaderNames::new(header_names)?;
        Ok(Self::build(
            config,
            reqwest::Client::new(),
            Some(OnceLock::new()),
            request_interceptors,
            Arc::new(names),
        ))
    }

    /// 使用调用方配置的 HTTP Client 构建服务（支持 default headers、代理、超时与连接池）。
    ///
    /// 对应 Java 通过 DefaultHttpComponentsClientBuilder 配置共享 HttpClient /
    /// request interceptors 的能力；所有子服务复用同一 Client。
    pub fn new_arc_with_http_client(
        config: Arc<dyn WxMaConfig>,
        client: reqwest::Client,
    ) -> Arc<Self> {
        Self::new_arc_with_http_client_and_interceptors(config, client, Vec::new())
    }

    /// Construct the service with an ordered per-request interceptor chain.
    pub fn new_arc_with_http_client_and_interceptors(
        config: Arc<dyn WxMaConfig>,
        client: reqwest::Client,
        request_interceptors: Vec<HttpRequestInterceptor>,
    ) -> Arc<Self> {
        // 外部客户端的代理、证书、默认头与连接池都必须复用。
        Self::build(config, client, None, request_interceptors, Arc::default())
    }

    fn build(
        config: Arc<dyn WxMaConfig>,
        client: reqwest::Client,
        upload_client: Option<OnceLock<reqwest::Client>>,
        request_interceptors: Vec<HttpRequestInterceptor>,
        upload_header_names: Arc<UploadHeaderNames>,
    ) -> Arc<Self> {
        let appid = config.app_id().to_string();
        let mut storages = HashMap::new();
        storages.insert(appid.clone(), config);
        let arc = Arc::new(Self {
            client,
            upload_client,
            sdk_upload: OnceLock::new(),
            upload_header_names,
            request_interceptors,
            config_storages: Mutex::new(storages),
            default_appid: appid,
            sub_services: OnceLock::new(),
        });
        // 先转 Arc<dyn WxMaService> 再降级为 Weak<dyn WxMaService>
        let dyn_arc: Arc<dyn WxMaService> = arc.clone();
        let weak = Arc::downgrade(&dyn_arc);
        let _ = arc.sub_services.set(SubServices {
            user: Arc::new(WxMaUserServiceImpl::new(weak.clone())),
            msg: Arc::new(WxMaMsgServiceImpl::new(weak.clone())),
            media: Arc::new(WxMaMediaServiceImpl::new(weak.clone())),
            kefu: Arc::new(WxMaKefuServiceImpl::new(weak.clone())),
            analysis: Arc::new(WxMaAnalysisServiceImpl::new(weak.clone())),
            code: Arc::new(WxMaCodeServiceImpl::new(weak.clone())),
            express: Arc::new(WxMaExpressServiceImpl::new(weak.clone())),
            security: Arc::new(WxMaSecurityServiceImpl::new(weak.clone())),
            setting: Arc::new(WxMaSettingServiceImpl::new(weak.clone())),
            subscribe: Arc::new(WxMaSubscribeServiceImpl::new(weak.clone())),
            share: Arc::new(WxMaShareServiceImpl::new(weak.clone())),
            scheme: Arc::new(WxMaSchemeServiceImpl::new(weak.clone())),
            link: Arc::new(WxMaLinkServiceImpl::new(weak.clone())),
            qrcode: Arc::new(WxMaQrcodeServiceImpl::new(weak.clone())),
            jsapi: Arc::new(WxMaJsapiServiceImpl::new(weak.clone())),
            plugin: Arc::new(WxMaPluginServiceImpl::new(weak.clone())),
            run: Arc::new(WxMaRunServiceImpl::new(weak.clone())),
            open_api: Arc::new(WxMaOpenApiServiceImpl::new(weak.clone())),
            internet: Arc::new(WxMaInternetServiceImpl::new(weak.clone())),
            shop_account: Arc::new(WxMaShopAccountServiceImpl::new(weak.clone())),
            shop_after_sale: Arc::new(WxMaShopAfterSaleServiceImpl::new(weak.clone())),
            shop_audit: Arc::new(WxMaShopAuditServiceImpl::new(weak.clone())),
            shop_cat: Arc::new(WxMaShopCatServiceImpl::new(weak.clone())),
            shop_coupon: Arc::new(WxMaShopCouponServiceImpl::new(weak.clone())),
            shop_delivery: Arc::new(WxMaShopDeliveryServiceImpl::new(weak.clone())),
            shop_img: Arc::new(WxMaShopImgServiceImpl::new(weak.clone())),
            shop_order: Arc::new(WxMaShopOrderServiceImpl::new(weak.clone())),
            shop_pay: Arc::new(WxMaShopPayServiceImpl::new(weak.clone())),
            shop_register: Arc::new(WxMaShopRegisterServiceImpl::new(weak.clone())),
            shop_sharer: Arc::new(WxMaShopSharerServiceImpl::new(weak.clone())),
            shop_spu: Arc::new(WxMaShopSpuServiceImpl::new(weak.clone())),
            product: Arc::new(WxMaProductServiceImpl::new(weak.clone())),
            product_order: Arc::new(WxMaProductOrderServiceImpl::new(weak.clone())),
            order_management: Arc::new(WxMaOrderManagementServiceImpl::new(weak.clone())),
            order_shipping: Arc::new(WxMaOrderShippingServiceImpl::new(weak.clone())),
            express_delivery_return: Arc::new(WxMaExpressDeliveryReturnServiceImpl::new(
                weak.clone(),
            )),
            immediate_delivery: Arc::new(WxMaImmediateDeliveryServiceImpl::new(weak.clone())),
            employee_relation: Arc::new(WxMaEmployeeRelationServiceImpl::new(weak.clone())),
            customservice_work: Arc::new(WxMaCustomserviceWorkServiceImpl::new(weak.clone())),
            live: Arc::new(WxMaLiveServiceImpl::new(weak.clone())),
            live_goods: Arc::new(WxMaLiveGoodsServiceImpl::new(weak.clone())),
            live_member: Arc::new(WxMaLiveMemberServiceImpl::new(weak.clone())),
            cloud: Arc::new(WxMaCloudServiceImpl::new(weak.clone())),
            vod: Arc::new(WxMaVodServiceImpl::new(weak.clone())),
            xpay: Arc::new(WxMaXPayServiceImpl::new(weak.clone())),
            marketing: Arc::new(WxMaMarketingServiceImpl::new(weak.clone())),
            promotion: Arc::new(WxMaPromotionServiceImpl::new(weak.clone())),
            intracity: Arc::new(WxMaIntracityServiceImpl::new(weak.clone())),
            complaint: Arc::new(WxMaComplaintServiceImpl::new(weak.clone())),
            device_subscribe: Arc::new(WxMaDeviceSubscribeServiceImpl::new(weak.clone())),
            face: Arc::new(WxMaFaceServiceImpl::new(weak.clone())),
            reimburse_invoice: Arc::new(WxMaReimburseInvoiceServiceImpl::new(weak.clone())),
            qrcode_jump: Arc::new(WxMaQrcodeJumpServiceImpl::new(weak.clone())),
            ocr: Arc::new(WxMaOcrServiceImpl::new(weak.clone())),
            img_proc: Arc::new(WxMaImgProcServiceImpl::new(weak.clone())),
        });
        arc
    }

    /// 子服务集合。
    fn services(&self) -> &SubServices {
        self.sub_services.get().expect("子服务已在构建时安装")
    }

    /// 设置当前小程序配置（对应 Java `setWxMaConfig`：appid 不能为 null）。
    pub fn set_config_storage(&self, config: Arc<dyn WxMaConfig>) -> Result<(), String> {
        let appid = config.app_id();
        if appid.is_empty() {
            return Err("appid不能设置为null".to_string());
        }
        let mut map = self.config_storages.lock().unwrap();
        map.clear();
        map.insert(appid.to_string(), config);
        Ok(())
    }

    /// 动态添加小程序配置（对应 Java `addConfig`）。
    pub fn add_config_storage(&self, miniapp_id: &str, config: Arc<dyn WxMaConfig>) {
        let mut map = self.config_storages.lock().unwrap();
        map.insert(miniapp_id.to_string(), config);
        wx_ma_config_holder::set(miniapp_id);
    }

    /// 动态移除小程序配置（对应 Java `removeConfig`）。
    ///
    /// 移除的是当前持有器指向的配置时，自动将剩余首个配置设为默认。
    pub fn remove_config_storage(&self, miniapp_id: &str) {
        let mut map = self.config_storages.lock().unwrap();
        if map.len() == 1 {
            // Java：已删除最后一个小程序配置，须立即补充新配置
            map.remove(miniapp_id);
            return;
        }
        if wx_ma_config_holder::get() == miniapp_id {
            map.remove(miniapp_id);
            if let Some(next) = map.keys().next() {
                wx_ma_config_holder::set(next.clone());
            }
            return;
        }
        map.remove(miniapp_id);
    }

    /// 切换到指定小程序（对应 Java `switchoverTo`）。
    pub fn switchover_to(&self, miniapp_id: &str) -> Result<(), String> {
        let map = self.config_storages.lock().unwrap();
        if map.contains_key(miniapp_id) {
            wx_ma_config_holder::set(miniapp_id);
            Ok(())
        } else {
            Err(format!(
                "无法找到对应【{miniapp_id}】的小程序配置信息，请核实！"
            ))
        }
    }
}

impl WxMaService for WxMaServiceImpl {
    fn wx_ma_config(&self) -> Arc<dyn WxMaConfig> {
        let map = self.config_storages.lock().unwrap();
        if map.len() == 1 {
            // 只有一个小程序，直接返回其配置
            return map.values().next().unwrap().clone();
        }
        let holder = wx_ma_config_holder::get();
        map.get(&holder)
            .cloned()
            .or_else(|| map.get(&self.default_appid).cloned())
            .unwrap_or_else(|| map.values().next().unwrap().clone())
    }

    fn http_client(&self) -> &reqwest::Client {
        &self.client
    }

    fn upload_http_client(&self) -> &reqwest::Client {
        let Some(client) = &self.upload_client else {
            return &self.client;
        };
        client.get_or_init(|| {
            use reqwest::header::{ACCEPT_ENCODING, CONNECTION, HeaderMap, HeaderValue};
            // 仅上传声明压缩能力，不改变令牌、下载和普通 API 的内容协商。
            let mut headers = HeaderMap::new();
            headers.insert(
                ACCEPT_ENCODING,
                HeaderValue::from_static("gzip, x-gzip, deflate"),
            );
            headers.insert(CONNECTION, HeaderValue::from_static("keep-alive"));
            reqwest::Client::builder()
                .http1_only()
                .http1_title_case_headers()
                .no_gzip()
                .no_deflate()
                .default_headers(headers)
                .user_agent(concat!("WxRust/", env!("CARGO_PKG_VERSION")))
                .build()
                .unwrap_or_else(|_| self.client.clone())
        })
    }

    fn upload_executor(&self) -> MediaUploadRequestExecutor {
        self.sdk_upload
            .get_or_init(|| {
                let executor = MediaUploadRequestExecutor::new_with_interceptors(
                    self.client.clone(),
                    self.http_request_interceptors(),
                );
                if self.upload_client.is_some() {
                    executor.with_sdk_hyper_headers(self.upload_header_names.clone())
                } else {
                    executor
                }
            })
            .clone()
    }

    fn http_request_interceptors(&self) -> Vec<HttpRequestInterceptor> {
        self.request_interceptors.clone()
    }

    fn user_service(&self) -> Option<Arc<dyn WxMaUserService>> {
        Some(self.services().user.clone())
    }

    fn msg_service(&self) -> Option<Arc<dyn WxMaMsgService>> {
        Some(self.services().msg.clone())
    }

    fn media_service(&self) -> Option<Arc<dyn WxMaMediaService>> {
        Some(self.services().media.clone())
    }

    fn kefu_service(&self) -> Option<Arc<dyn WxMaKefuService>> {
        Some(self.services().kefu.clone())
    }

    fn analysis_service(&self) -> Option<Arc<dyn WxMaAnalysisService>> {
        Some(self.services().analysis.clone())
    }

    fn code_service(&self) -> Option<Arc<dyn WxMaCodeService>> {
        Some(self.services().code.clone())
    }

    fn express_service(&self) -> Option<Arc<dyn WxMaExpressService>> {
        Some(self.services().express.clone())
    }

    fn security_service(&self) -> Option<Arc<dyn WxMaSecurityService>> {
        Some(self.services().security.clone())
    }

    fn setting_service(&self) -> Option<Arc<dyn WxMaSettingService>> {
        Some(self.services().setting.clone())
    }

    fn subscribe_service(&self) -> Option<Arc<dyn WxMaSubscribeService>> {
        Some(self.services().subscribe.clone())
    }

    fn share_service(&self) -> Option<Arc<dyn WxMaShareService>> {
        Some(self.services().share.clone())
    }

    fn scheme_service(&self) -> Option<Arc<dyn WxMaSchemeService>> {
        Some(self.services().scheme.clone())
    }

    fn link_service(&self) -> Option<Arc<dyn WxMaLinkService>> {
        Some(self.services().link.clone())
    }

    fn qrcode_service(&self) -> Option<Arc<dyn WxMaQrcodeService>> {
        Some(self.services().qrcode.clone())
    }

    fn jsapi_service(&self) -> Option<Arc<dyn WxMaJsapiService>> {
        Some(self.services().jsapi.clone())
    }

    fn plugin_service(&self) -> Option<Arc<dyn WxMaPluginService>> {
        Some(self.services().plugin.clone())
    }

    fn run_service(&self) -> Option<Arc<dyn WxMaRunService>> {
        Some(self.services().run.clone())
    }

    fn open_api_service(&self) -> Option<Arc<dyn WxMaOpenApiService>> {
        Some(self.services().open_api.clone())
    }

    fn internet_service(&self) -> Option<Arc<dyn WxMaInternetService>> {
        Some(self.services().internet.clone())
    }

    fn shop_account_service(&self) -> Option<Arc<dyn WxMaShopAccountService>> {
        Some(self.services().shop_account.clone())
    }

    fn shop_after_sale_service(&self) -> Option<Arc<dyn WxMaShopAfterSaleService>> {
        Some(self.services().shop_after_sale.clone())
    }

    fn shop_audit_service(&self) -> Option<Arc<dyn WxMaShopAuditService>> {
        Some(self.services().shop_audit.clone())
    }

    fn shop_cat_service(&self) -> Option<Arc<dyn WxMaShopCatService>> {
        Some(self.services().shop_cat.clone())
    }

    fn shop_coupon_service(&self) -> Option<Arc<dyn WxMaShopCouponService>> {
        Some(self.services().shop_coupon.clone())
    }

    fn shop_delivery_service(&self) -> Option<Arc<dyn WxMaShopDeliveryService>> {
        Some(self.services().shop_delivery.clone())
    }

    fn shop_img_service(&self) -> Option<Arc<dyn WxMaShopImgService>> {
        Some(self.services().shop_img.clone())
    }

    fn shop_order_service(&self) -> Option<Arc<dyn WxMaShopOrderService>> {
        Some(self.services().shop_order.clone())
    }

    fn shop_pay_service(&self) -> Option<Arc<dyn WxMaShopPayService>> {
        Some(self.services().shop_pay.clone())
    }

    fn shop_register_service(&self) -> Option<Arc<dyn WxMaShopRegisterService>> {
        Some(self.services().shop_register.clone())
    }

    fn shop_sharer_service(&self) -> Option<Arc<dyn WxMaShopSharerService>> {
        Some(self.services().shop_sharer.clone())
    }

    fn shop_spu_service(&self) -> Option<Arc<dyn WxMaShopSpuService>> {
        Some(self.services().shop_spu.clone())
    }

    fn product_service(&self) -> Option<Arc<dyn WxMaProductService>> {
        Some(self.services().product.clone())
    }

    fn product_order_service(&self) -> Option<Arc<dyn WxMaProductOrderService>> {
        Some(self.services().product_order.clone())
    }

    fn order_management_service(&self) -> Option<Arc<dyn WxMaOrderManagementService>> {
        Some(self.services().order_management.clone())
    }

    fn order_shipping_service(&self) -> Option<Arc<dyn WxMaOrderShippingService>> {
        Some(self.services().order_shipping.clone())
    }

    fn express_delivery_return_service(&self) -> Option<Arc<dyn WxMaExpressDeliveryReturnService>> {
        Some(self.services().express_delivery_return.clone())
    }

    fn immediate_delivery_service(&self) -> Option<Arc<dyn WxMaImmediateDeliveryService>> {
        Some(self.services().immediate_delivery.clone())
    }

    fn employee_relation_service(&self) -> Option<Arc<dyn WxMaEmployeeRelationService>> {
        Some(self.services().employee_relation.clone())
    }

    fn customservice_work_service(&self) -> Option<Arc<dyn WxMaCustomserviceWorkService>> {
        Some(self.services().customservice_work.clone())
    }

    fn live_service(&self) -> Option<Arc<dyn WxMaLiveService>> {
        Some(self.services().live.clone())
    }

    fn live_goods_service(&self) -> Option<Arc<dyn WxMaLiveGoodsService>> {
        Some(self.services().live_goods.clone())
    }

    fn live_member_service(&self) -> Option<Arc<dyn WxMaLiveMemberService>> {
        Some(self.services().live_member.clone())
    }

    fn cloud_service(&self) -> Option<Arc<dyn WxMaCloudService>> {
        Some(self.services().cloud.clone())
    }

    fn vod_service(&self) -> Option<Arc<dyn WxMaVodService>> {
        Some(self.services().vod.clone())
    }

    fn xpay_service(&self) -> Option<Arc<dyn WxMaXPayService>> {
        Some(self.services().xpay.clone())
    }

    fn marketing_service(&self) -> Option<Arc<dyn WxMaMarketingService>> {
        Some(self.services().marketing.clone())
    }

    fn promotion_service(&self) -> Option<Arc<dyn WxMaPromotionService>> {
        Some(self.services().promotion.clone())
    }

    fn intracity_service(&self) -> Option<Arc<dyn WxMaIntracityService>> {
        Some(self.services().intracity.clone())
    }

    fn complaint_service(&self) -> Option<Arc<dyn WxMaComplaintService>> {
        Some(self.services().complaint.clone())
    }

    fn device_subscribe_service(&self) -> Option<Arc<dyn WxMaDeviceSubscribeService>> {
        Some(self.services().device_subscribe.clone())
    }

    fn face_service(&self) -> Option<Arc<dyn WxMaFaceService>> {
        Some(self.services().face.clone())
    }

    fn reimburse_invoice_service(&self) -> Option<Arc<dyn WxMaReimburseInvoiceService>> {
        Some(self.services().reimburse_invoice.clone())
    }

    fn qrcode_jump_service(&self) -> Option<Arc<dyn WxMaQrcodeJumpService>> {
        Some(self.services().qrcode_jump.clone())
    }

    fn ocr_service(&self) -> Option<Arc<dyn WxOcrService>> {
        Some(self.services().ocr.clone())
    }

    fn img_proc_service(&self) -> Option<Arc<dyn WxImgProcService>> {
        Some(self.services().img_proc.clone())
    }
}
