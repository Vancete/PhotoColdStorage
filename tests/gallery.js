// Prueba de la página creada por el motor, sin depender de las variables de la galería.
(() => {
  const marker=document.createElement("div");
  marker.style.cssText="position:fixed;left:0;top:0;width:18px;height:18px;z-index:5000;background:#aa1800";
  document.body.appendChild(marker);
  function check(ok,reason) {
    if (!ok) {
      document.querySelector("dialog")?.close();
      document.querySelector("h1").textContent=reason;
      throw new Error(reason);
    }
  }
  check(innerWidth === Number(new URLSearchParams(location.search).get("px")), "Ancho de galería incorrecto");
  const input=document.querySelector("input");
  const modal=document.querySelector("dialog");
  const hits=()=>Array.from(document.querySelectorAll("figure:not([hidden])"));
  const find=(text,n)=>{
    input.value=text;
    input.dispatchEvent(new Event("input",{bubbles:true}));
    check(hits().length===n && document.querySelector("#matches").textContent===n+" de 6","Filtro incorrecto");
    check(document.querySelector("#empty").hidden===(n>0),"Aviso de lista vacía incorrecto");
  };
  const key=(node,s)=>node.dispatchEvent(new KeyboardEvent("keydown",{key:s,bubbles:true,cancelable:true}));
  const view=(name,position,total)=>{
    check(modal.open, "Falta el visor de miniaturas");
    check(document.querySelector("#caption").textContent.endsWith(name),"Se ha abierto otra imagen");
    check(document.querySelector("#position").textContent.startsWith(position+" de "+total+" ·"),"Posición incorrecta");
    check(document.querySelector("#photo").src.startsWith("data:image/jpeg;base64,"),"La miniatura no es local");
    check(modal.scrollWidth<=modal.clientWidth+1, "El visor desborda la pantalla");
  };
  check(document.documentElement.scrollWidth<=document.documentElement.clientWidth, "La página desborda la pantalla");
  check(!document.querySelector(".tools").hidden, "No se puede buscar");
  check(hits().length===6, "Faltan entradas");
  check(hits().filter(node=>node.getAttribute("role")==="button").length===4, "Faltan miniaturas accesibles");
  check(hits().every(node=>!node.querySelector("span").textContent.includes("Invalid")), "Fecha no válida");
  find("DIA mar",4);
  find("  FRIO   dia   ",3);
  check(document.querySelectorAll("section:not([hidden])").length===1,"La carpeta vacía sigue visible");
  const first=hits()[0];
  check(first.tabIndex===0 && first.getAttribute("aria-label").includes("Frío 01.jpg"),"Falta la etiqueta de lectura");
  first.focus();
  key(first,"Enter"); view("Frío 01.jpg",1,3);
  key(modal,"ArrowLeft"); view("Frío 03.jpg",3,3);
  document.querySelector("#next").click(); view("Frío 01.jpg",1,3);
  key(modal,"ArrowRight"); view("Frío 02.jpg",2,3);
  document.querySelector("#prev").click(); view("Frío 01.jpg",1,3);
  document.querySelector("#close").click();
  check(!modal.open, "No se cerró el visor");
  find("ningún resultado",0);
  find("plaza",1);
  key(hits()[0]," "); view("Plaza.jpg",1,1);
  document.querySelector("#next").click(); view("Plaza.jpg",1,1);
  document.querySelector("#close").click();
  find("apuntes",1);
  check(!hits()[0].querySelector("img"),"Miniatura en un documento de texto");
  find("",6);
  check(document.documentElement.scrollWidth<=document.documentElement.clientWidth, "La página final desborda la pantalla");
  marker.style.background="#20c880";
})();
